//! Run an ensemble and the model's separately authored deterministic fallback.
use sde_core::{SimulationOptions, simulate};
use sde_sbmlsim::{BuildOptions, CompiledSystem};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let build = BuildOptions::with_cache_directory(dir.path().into());
    let xml = include_str!("../../../examples/ou.xml");
    let sde = CompiledSystem::compile(xml, &build)?;
    let ode = CompiledSystem::compile_ode(xml, &build)?;
    let options = SimulationOptions {
        t_end: 1.,
        trajectories: 256,
        ..Default::default()
    };
    let paths = simulate(&sde, sde.initial(), &options)?;
    let fallback = simulate(
        &ode,
        ode.initial(),
        &SimulationOptions {
            trajectories: 1,
            ..options
        },
    )?;
    println!(
        "{} at t=1, ensemble mean {:.6}, variance {:.6}, core ODE {:.6}",
        sde.state_ids()[0],
        paths.mean.last().unwrap()[0],
        paths.variance.last().unwrap()[0],
        fallback.mean.last().unwrap()[0]
    );
    Ok(())
}
