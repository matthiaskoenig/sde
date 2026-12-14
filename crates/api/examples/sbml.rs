//! Execute an annotated SBML ensemble from the command line.

use sde_api::{ModelSpec, SimulationRequest, simulate};
use sde_core::SimulationOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "examples/transfer.xml".into());
    let xml = std::fs::read_to_string(path)?;
    let result = simulate(&SimulationRequest {
        nonlinear_solver: Default::default(),
        model: ModelSpec::Sbml { xml },
        options: SimulationOptions {
            t_end: 2.0,
            ..Default::default()
        },
    })?;
    println!("states: {:?}", result.model.state_ids);
    println!("channels: {:?}", result.model.noise_ids);
    println!("final mean: {:?}", result.result.mean.last().unwrap());
    Ok(())
}
