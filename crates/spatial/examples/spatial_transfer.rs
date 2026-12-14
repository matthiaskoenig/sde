//! Lie splitting on two finite volumes with a no-flux outer boundary.
mod common;
use common::Transfer;
use sde_core::{Error, Method};
use sde_spatial::{BatchStepper, Coordinates};

fn main() -> Result<(), Error> {
    let volumes = [10., 40.];
    let mut batch = BatchStepper::new(
        &Transfer,
        Method::EulerMaruyama,
        &[13, 47],
        &volumes,
        Coordinates::Concentration,
    )?;
    let mut state = [100., 1., 10., 2.];
    let amount = |x: &[f64]| volumes[0] * (x[0] + x[1]) + volumes[1] * (x[2] + x[3]);
    let initial = amount(&state);
    let h = 0.01;
    for step in 0..100 {
        batch.step_seeded(&Transfer, step as f64 * h, &mut state, h, 42, step)?;
        for j in 0..2 {
            let flux = h * 2. * (state[j] - state[2 + j]);
            state[j] -= flux / volumes[0];
            state[2 + j] += flux / volumes[1];
        }
        assert!((amount(&state) - initial).abs() < 1e-10);
    }
    println!("concentrations {state:?}, total amount {}", amount(&state));
    Ok(())
}
