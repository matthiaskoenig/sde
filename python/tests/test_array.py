"""Sample arrays at output times: layout, blocks of trajectories, threads and buffers."""

from array import array

import pytest
import sde

TRANSFER = {
    "kind": "transfer",
    "rate": 0.2,
    "sigma": 0.1,
    "initial_a": 8.0,
    "initial_b": 2.0,
}
TIMES = [0.0, 0.5, 2.0]


def test_array_matches_ensemble_paths() -> None:
    samples = sde.simulate_array(
        TRANSFER, times=TIMES, variables=["B", "A"], trajectories=6, seed=7, threads=2
    )
    assert (samples.shape, samples.format, samples.readonly) == ((6, 2, 3), "d", False)
    paths = sde.simulate(TRANSFER, t_end=0.5, trajectories=6, seed=7)["paths"]
    for row, path in zip(samples.tolist(), paths, strict=True):
        assert [row[1][0], row[0][0]] == path[0] == [8.0, 2.0]
        assert [row[1][1], row[0][1]] == path[50]
        assert row[0][2] + row[1][2] == pytest.approx(10.0, abs=1e-12)


def test_blocks_and_threads_do_not_change_trajectories() -> None:
    whole = sde.simulate_array(TRANSFER, times=TIMES, trajectories=50, seed=3, threads=1)
    for threads in (1, 4, None):
        first = sde.simulate_array(TRANSFER, times=TIMES, trajectories=20, seed=3, threads=threads)
        second = sde.simulate_array(
            TRANSFER, times=TIMES, trajectories=30, first_trajectory=20, seed=3, threads=threads
        )
        assert first.tobytes() + second.tobytes() == whole.tobytes()
    other = sde.simulate_array(TRANSFER, times=TIMES, trajectories=50, seed=4)
    assert other.tobytes() != whole.tobytes()


def test_defaults_to_all_states_of_the_model() -> None:
    info = sde.model_info(TRANSFER)
    assert info == sde.simulate(TRANSFER, t_end=0.1, trajectories=1)["model"]
    assert info["state_ids"] == ["A", "B"]
    samples = sde.simulate_array(TRANSFER, times=[1.0], trajectories=2)
    assert samples.shape == (2, 2, 1)
    selected = sde.simulate_array(TRANSFER, times=[1.0], trajectories=2, variables=["B"])
    assert selected.tolist() == [[row[1]] for row in samples.tolist()]


def test_fills_a_caller_buffer() -> None:
    expected = sde.simulate_array(TRANSFER, times=TIMES, trajectories=4)
    out = array("d", bytes(8 * 4 * 2 * 3))
    samples = sde.simulate_array(TRANSFER, times=TIMES, trajectories=4, out=out)
    assert samples.shape == (4, 2, 3)
    assert out.tobytes() == samples.tobytes() == expected.tobytes()


def test_wraps_as_numpy_array_without_copy() -> None:
    numpy = pytest.importorskip("numpy")
    out = numpy.zeros((4, 2, 3))
    samples = numpy.asarray(sde.simulate_array(TRANSFER, times=TIMES, trajectories=4, out=out))
    assert samples.shape == (4, 2, 3) and numpy.shares_memory(samples, out)
    assert numpy.allclose(samples.sum(axis=1), 10.0)


@pytest.mark.parametrize(
    ("arguments", "message"),
    [
        ({"variables": ["A", "C"]}, 'unknown variable "C"'),
        ({"variables": []}, "at least one"),
        ({"times": []}, "at least one"),
        ({"times": [1.0, 0.5]}, "strictly increasing"),
        ({"times": [-1.0]}, "not before t_start"),
        ({"trajectories": 0}, "at least one"),
        ({"first_trajectory": -1}, "invalid simulation request"),
        ({"threads": 0}, "at least one thread"),
        ({"dt": 0.0}, "step size"),
        ({"method": "euler_heun"}, "interpretation"),
        ({"out": array("d", [0.0])}, "out must hold 2 x 2 x 3 values"),
        ({"out": array("f", bytes(48))}, "float64"),
        ({"out": bytes(96)}, "writable"),
    ],
)
def test_invalid_array_requests(arguments: dict, message: str) -> None:
    request = {"times": TIMES, "trajectories": 2} | arguments
    with pytest.raises(ValueError, match=message):
        sde.simulate_array(TRANSFER, **request)


def test_failed_request_leaves_the_buffer_unchanged() -> None:
    out = array("d", [7.0] * 12)
    growth = {"kind": "geometric_brownian", "mu": 1e6, "sigma": 0.0, "initial": 1.0}
    with pytest.raises(ValueError, match="non-finite"):
        sde.simulate_array(growth, times=TIMES, trajectories=4, out=out)
    assert out.tolist() == [7.0] * 12
