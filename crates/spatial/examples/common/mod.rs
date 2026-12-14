use sde_core::{Error, Interpretation, SdeSystem};

/// A -> B with one shared reaction channel, rate 0.3 per second.
/// Concentrations are in particles per reference volume.
pub struct Transfer;

impl SdeSystem for Transfer {
    fn dimension(&self) -> usize {
        2
    }
    fn noise_dimension(&self) -> usize {
        1
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        let rate = 0.3 * x[0];
        out.copy_from_slice(&[-rate, rate]);
        Ok(())
    }
    fn diffusion(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        if x[0] < 0. {
            return Err(Error::Model("negative propensity".into()));
        }
        let noise = (0.3 * x[0]).sqrt();
        out.copy_from_slice(&[-noise, noise]);
        Ok(())
    }
}
