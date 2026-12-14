"""Exercise the optional native sbmlsim-core backend through an installed wheel."""

from array import array
from pathlib import Path

import pytest
import sde

EXAMPLES = Path(__file__).parents[2] / "examples"
COMPILED = sde.about()["compiled_sbml"]
native = pytest.mark.skipif(not COMPILED, reason="requires the compiled-sbml feature")


def compiled(name: str, cache: Path) -> dict[str, str]:
    xml = (EXAMPLES / f"{name}.xml").read_text(encoding="utf-8")
    return {"kind": "compiled_sbml", "xml": xml, "cache_directory": str(cache)}


@pytest.mark.skipif(COMPILED, reason="checks the portable build")
def test_unavailable_native_backend(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="native build with the compiled-sbml feature"):
        sde.simulate(compiled("ou", tmp_path))


@native
def test_compiled_ensemble_and_explicit_fallback(tmp_path: Path) -> None:
    model = compiled("ou", tmp_path)
    model["xml"] = model["xml"].replace("<ci>mu</ci>", "<cn>12</cn>", 1)
    result = sde.simulate(model, t_end=0.25, dt=0.25, trajectories=8)
    assert result["model"]["id"] == "ornstein_uhlenbeck"
    assert result["model"]["noise_ids"] == ["rule:x"]
    assert result["variance"][-1][0] > 0
    assert sde.step(model, [3], time=0, dt=0.25, increments=[0])["state"] == [5.25]
    ode = sde.simulate({**model, "ode": True}, t_end=0.25, dt=0.25, trajectories=1)
    assert ode["model"]["noise_ids"] == []
    assert ode["mean"][-1] == [2.5]


@native
def test_compiled_batch_shared_channel(tmp_path: Path) -> None:
    model = compiled("transfer", tmp_path)
    batch = sde.PreparedBatch(model, element_ids=[7, 9], volumes=[1, 1])
    assert batch.info["model"]["state_ids"] == ["A", "B"]
    assert batch.info["model"]["noise_ids"] == ["reaction:transfer"]
    states = array("d", batch.initial_states())
    batch.step(states, array("d", [0.5, -0.5]), time=0, dt=0.25)
    assert list(states) == pytest.approx([9.15, 0.85, 9.35, 0.65])
    with pytest.raises(ValueError, match="native coordinates"):
        sde.PreparedBatch(model, element_ids=[7], volumes=[1], coordinates="concentration")


@native
def test_sparse_channels_and_implicit_drift(tmp_path: Path) -> None:
    model = compiled("ou", tmp_path)
    model["xml"] = (
        model["xml"]
        .replace('id="mu" value="1" constant="true"', 'id="mu" value="1" constant="false"')
        .replace(
            "</listOfRules>",
            """<rateRule variable="mu" xmlns:sde="urn:sbmlsim:sde:0" sde:integral="ito">
        <sde:diffusionTerm>
          <math xmlns="http://www.w3.org/1998/Math/MathML"><cn>2</cn></math>
        </sde:diffusionTerm>
        </rateRule></listOfRules>""",
        )
    )
    result = sde.step(
        model,
        [3, 1],
        time=0,
        dt=0.25,
        increments=[0.5, -0.5],
        method="drift_implicit_euler_maruyama",
    )
    assert result["state"] == pytest.approx([3.3 / 1.25, 0])
