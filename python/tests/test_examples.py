"""Runnable SBML files distributed with the API guides and browser examples."""

from pathlib import Path

import pytest
import sde

EXAMPLES = Path(__file__).resolve().parents[2] / "examples"


@pytest.mark.parametrize(
    ("name", "method", "states", "channels"),
    [
        ("ou", "euler_maruyama", 1, 1),
        ("geometric_brownian", "euler_maruyama", 1, 1),
        ("transfer", "euler_maruyama", 2, 1),
        ("spatial_lattice", "euler_maruyama", 21, 21),
        ("stiff_ou", "drift_implicit_euler_maruyama", 1, 1),
        ("stratonovich", "euler_heun", 1, 1),
    ],
)
def test_load_and_run_bundled_sbml(name: str, method: str, states: int, channels: int) -> None:
    result = sde.simulate(
        (EXAMPLES / f"{name}.xml").read_text(),
        t_end=0.5,
        dt=0.05,
        trajectories=2,
        seed=42,
        method=method,
    )
    assert len(result["model"]["state_ids"]) == states
    assert len(result["model"]["noise_ids"]) == channels
    assert result["times"][-1] == 0.5
    assert len(result["paths"]) == 2
    assert all(len(state) == states for path in result["paths"] for state in path)


def test_sbml_spatial_lattice_matches_coupled_browser_model() -> None:
    options = {"t_end": 0.5, "dt": 0.05, "trajectories": 2, "seed": 42}
    document = (EXAMPLES / "spatial_lattice.xml").read_text()
    actual = sde.simulate(document, **options)
    reference = sde.simulate(
        {
            "kind": "spatial",
            "initial": [float(i == 10) for i in range(21)],
            "transport": 0.7,
            "mu": 0.0,
            "tau": 10.0,
            "sigma": 0.05,
        },
        **options,
    )
    values = [value for path in actual["paths"] for state in path for value in state]
    expected = [value for path in reference["paths"] for state in path for value in state]
    assert values == pytest.approx(expected, abs=1e-14)
