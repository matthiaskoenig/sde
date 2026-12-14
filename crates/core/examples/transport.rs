//! Two spatial elements exchange material after each local reaction update.
//! Each element has a persistent independent stream. Within each element,
//! a shared reaction noise channel transfers equal and opposite amounts.

use sde_core::{Error, Interpretation, Method, NoiseStream, SdeSystem, Stepper};

struct Transfer;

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
        let rate = 0.2 * x[0];
        out.copy_from_slice(&[-rate, rate]);
        Ok(())
    }
    fn diffusion(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        let amplitude = 0.05 * x[0];
        out.copy_from_slice(&[-amplitude, amplitude]);
        Ok(())
    }
}

fn main() -> Result<(), Error> {
    let mut elements = [[10., 0.], [2., 3.]];
    let mut streams = [NoiseStream::new(42, 0), NoiseStream::new(42, 1)];
    let mut solver = Stepper::new(&Transfer, Method::EulerMaruyama)?;
    let h = 0.01;
    let mut dw = [0.];
    for i in 0..100 {
        for (x, stream) in elements.iter_mut().zip(&mut streams) {
            stream.fill(h, &mut dw)?;
            solver.step(&Transfer, i as f64 * h, x, h, &dw)?;
        }
        let [left, right] = &mut elements;
        for (a, b) in left.iter_mut().zip(right) {
            let flux = h * 0.1 * (*a - *b);
            *a -= flux;
            *b += flux;
        }
    }
    assert!((elements.iter().flatten().sum::<f64>() - 15.).abs() < 1e-12);
    println!("{elements:?}");
    Ok(())
}
