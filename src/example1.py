from diffeqpy import de
import matplotlib.pyplot as plt

# ------------------------------
mu = 1.0
tau = 1.0
# ------------------------------

def f(y, p, t):
    return -(mu - y) / tau


def example_ode(mu, tau):
    """SBML."""



    y0 = 10
    tspan = (0., 1.)
    prob = de.ODEProblem(f, y0, tspan)
    sol = de.solve(prob)


    f, ax = plt.subplot(nrows=1, ncols=1)
    ax.plot(sol.t, sol.u)
    ax.set_xlabel('time')
    ax.set_ylabel('y')

    plt.show()

def example_sde(mu, tau):
    """SBML."""

    def f(y, p, t):
        return (mu - y)/tau

    y0 = 10
    tspan = (0., 10.)
    prob = de.ODEProblem(f, y0, tspan)
    sol = de.solve(prob)

    f, ax = plt.subplot(nrows=1, ncols=1)
    ax.plot(sol.t, sol.u)
    ax.set_xlabel('time')
    ax.set_ylabel('y')

    plt.show()


if __name__ == "__main__":

    example_ode(mu, tau)

