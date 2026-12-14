"""Compare deterministic and stochastic mean reversion using the native solver.

Run with ``uv run python src/example1.py``. Open the browser lab for plots.
"""

from sde import SimulationResult, simulate


def example_ode(mu: float, tau: float) -> SimulationResult:
    """Integrate the deterministic zero-noise limit with fixed Euler steps."""
    return simulate(
        {"kind": "ornstein_uhlenbeck", "mu": mu, "tau": tau, "sigma": 0.0, "initial": 10.0},
        t_end=10.0,
        dt=0.01,
        trajectories=1,
    )


def example_sde(mu: float, tau: float, sigma: float = 0.6) -> SimulationResult:
    """Integrate the Itô equation with an explicitly specified noise coefficient."""
    return simulate(
        {"kind": "ornstein_uhlenbeck", "mu": mu, "tau": tau, "sigma": sigma, "initial": 10.0},
        t_end=10.0,
        dt=0.01,
        trajectories=32,
        seed=42,
    )


if __name__ == "__main__":
    for label, result in [("ODE limit", example_ode(1.0, 1.0)), ("SDE", example_sde(1.0, 1.0))]:
        print(
            f"{label}: final mean={result['mean'][-1][0]:.6f}, "
            f"variance={result['variance'][-1][0]:.6f}"
        )
