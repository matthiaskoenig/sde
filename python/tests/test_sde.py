"""Exercise the installed Python wheel through the public package."""

from array import array
from importlib.metadata import version
from pathlib import Path
from statistics import mean

import pytest
import sde

OU = {
    "kind": "ornstein_uhlenbeck",
    "mu": 1.0,
    "tau": 2.0,
    "sigma": 0.5,
    "initial": 0.0,
}


def test_engine_version() -> None:
    assert sde.__version__ == version("sde-core")
    assert sde.about()["contract"] == "sde/1"
    assert sde.about()["version"] == sde.__version__


def test_seeded_ensemble() -> None:
    result = sde.simulate(OU, t_end=1, trajectories=12, seed=7)
    assert result == sde.simulate(OU, t_end=1, trajectories=12, seed=7)
    assert result["contract"] == "sde/1"
    assert len(result["paths"]) == 12
    assert len(result["times"]) == 101
    assert result["times"][-1] == pytest.approx(1.0)
    assert all(path[0] == [0.0] for path in result["paths"])
    assert result["variance"][0] == [0.0]
    assert result["variance"][-1][0] > 0
    assert result["mean"][-1][0] == pytest.approx(mean(path[-1][0] for path in result["paths"]))


def test_transfer_conserves_total_in_every_path() -> None:
    model = {
        "kind": "transfer",
        "rate": 0.2,
        "sigma": 0.1,
        "initial_a": 8.0,
        "initial_b": 2.0,
    }
    result = sde.simulate(model, t_end=2, trajectories=8)
    for path in result["paths"]:
        for a, b in path:
            assert a + b == pytest.approx(10.0, abs=1e-12)


def test_step_uses_supplied_increment() -> None:
    result = sde.step(OU, (2.0,), time=1.0, dt=0.25, increments=[0.4])
    assert result["time"] == 1.25
    assert result["state"] == pytest.approx([2.0 + (1 - 2) / 2 * 0.25 + 0.5 * 0.4])


@pytest.mark.parametrize("dt", [0.0, -0.5, float("nan")])
def test_invalid_step_size(dt: float) -> None:
    with pytest.raises(ValueError):
        sde.simulate(OU, dt=dt)


def test_missing_increment() -> None:
    with pytest.raises(ValueError):
        sde.step(OU, [1.0], time=0.0, dt=0.25, increments=[])


def test_sbml_xml_string() -> None:
    xml = (Path(__file__).parents[2] / "examples" / "ou.xml").read_text(encoding="utf-8")
    result = sde.simulate(xml, t_end=0.5, trajectories=8)
    assert len(result["model"]["noise_ids"]) == 1
    assert result["variance"][-1][0] > 0
    assert result["model"]["state_ids"] == ["x"]
    assert sde.step(xml, [3.0], time=0.0, dt=0.25, increments=[0.5])["state"] == pytest.approx(
        [3.0 + (1 - 3) * 0.25 + 0.6 * 0.5]
    )


def test_stratonovich_requires_compatible_method() -> None:
    xml = (Path(__file__).parents[2] / "examples" / "stratonovich.xml").read_text(encoding="utf-8")
    with pytest.raises(ValueError):
        sde.simulate(xml, t_end=0.5)
    result = sde.simulate(xml, t_end=0.5, method="euler_heun")
    assert result["model"]["interpretation"] == "stratonovich"


def test_packed_transfer_conserves_each_element() -> None:
    model = {"kind": "transfer", "rate": 0.25, "sigma": 0.5, "initial_a": 1, "initial_b": 0}
    batch = sde.PreparedBatch(model, element_ids=[3, 5], volumes=[1, 1])
    assert batch.info["states_per_element"] == 2
    assert batch.info["channels_per_element"] == 1
    states = array("d", batch.initial_states())
    increments = memoryview(array("d", [0.25, -0.25])).toreadonly()
    assert batch.step(memoryview(states), increments, time=1, dt=0.5) == 1.5
    assert list(states) == [0.75, 0.25, 1, 0]


def test_buffers_and_atomic_update() -> None:
    with pytest.raises(ValueError, match="duplicate"):
        sde.PreparedBatch(OU, element_ids=[5, 5], volumes=[1, 1])
    batch = sde.PreparedBatch(OU, element_ids=[4, 5], volumes=[1, 1])
    states = array("d", batch.initial_states())
    increments = array("d", [1, 1])
    with pytest.raises(BufferError):
        batch.step(array("f", states), increments, time=0, dt=1)
    with pytest.raises(ValueError, match="writable"):
        batch.step(memoryview(states).toreadonly(), increments, time=0, dt=1)
    with pytest.raises(ValueError, match="contiguous"):
        batch.step(states, memoryview(increments * 2)[::2], time=0, dt=1)
    with pytest.raises(ValueError):
        batch.step(states, array("d", [1, float("nan")]), time=0, dt=1)
    assert list(states) == batch.initial_states()
    batch.step(states, increments, time=0, dt=1)
    assert list(states) == [1, 1]


def test_seeded_elements_retain_full_width_ids_on_permutation() -> None:
    maximum = 2**64 - 1

    def advance(ids: list[int]) -> list[float]:
        batch = sde.PreparedBatch(OU, element_ids=ids, volumes=[1, 1])
        states = array("d", batch.initial_states())
        end = batch.step_seeded(states, time=0, dt=0.25, seed=maximum, step_index=maximum)
        assert end == 0.25
        return list(states)

    values = advance([maximum, maximum - 1])
    assert values[0] != values[1]
    assert values == advance([maximum - 1, maximum])[::-1]


@pytest.mark.parametrize(
    ("coordinates", "expected"),
    [("native", [1.5, 1.5]), ("concentration", [1.5, 1.25]), ("amount", [1.5, 5])],
)
def test_volume_scaling(coordinates: str, expected: list[float]) -> None:
    batch = sde.PreparedBatch(
        {**OU, "initial": 1}, element_ids=[1, 2], volumes=[1, 4], coordinates=coordinates
    )
    states = array("d", batch.initial_states())
    batch.step(states, array("d", [1, 1]), time=0, dt=0.125)
    assert list(states) == expected


@pytest.mark.parametrize("backend", sde.about()["nonlinear_solvers"])
def test_stiff_drift(backend: str) -> None:
    model = {**OU, "tau": 0.05, "sigma": 0.0}
    method = "drift_implicit_euler_maruyama"
    batch = sde.PreparedBatch(
        model, element_ids=[1], volumes=[1], method=method, nonlinear_solver=backend
    )
    assert batch.info["nonlinear_solver"] == backend
    states = array("d", batch.initial_states())
    batch.step(states, array("d", [0]), time=0, dt=0.25)
    assert states[0] == pytest.approx(5 / 6)
    result = sde.simulate(model, method=method, nonlinear_solver=backend, dt=0.25, t_end=0.25)
    assert result["mean"][-1] == pytest.approx([5 / 6])
    point = sde.step(
        model, [0], increments=[0], method=method, nonlinear_solver=backend, time=0, dt=0.25
    )
    assert point["state"] == pytest.approx([5 / 6])
