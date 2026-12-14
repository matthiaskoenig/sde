//! Host contracts, including failure of a later element.
#[path = "../examples/common/mod.rs"]
mod common;
use common::Transfer;
use sde_core::{Error, Interpretation, Method, SdeSystem};
use sde_sbml::SbmlSystem;
use sde_spatial::{BatchStepper, Coordinates};

const EM: Method = Method::EulerMaruyama;
fn batch(coords: Coordinates) -> BatchStepper {
    BatchStepper::new(&Transfer, EM, &[4, 17], &[1., 4.], coords).unwrap()
}

#[test]
fn shared_sbml_channel_respects_distinct_initial_states() {
    let model = SbmlSystem::from_xml(include_str!("../../../examples/transfer.xml")).unwrap();
    let mut solver =
        BatchStepper::new(&model, EM, &[1, 2], &[1., 7.], Coordinates::Native).unwrap();
    let mut x = [10., 2., 20., 4.];
    solver.step(&model, 0., &mut x, 0.1, &[0.5, -0.5]).unwrap();
    for (got, expected) in x.into_iter().zip([9.6, 2.4, 19.5, 4.5]) {
        assert!((got - expected).abs() < 1e-13);
    }
    assert_eq!(x[0] + x[1], 12.);
    assert_eq!(x[2] + x[3], 24.);
}

#[test]
fn amounts_and_concentrations_match_the_same_chemical_step() {
    let mut x = [30., 2., 30., 2.];
    let mut n = [30., 2., 120., 8.];
    batch(Coordinates::Concentration)
        .step(&Transfer, 0., &mut x, 1., &[2., 2.])
        .unwrap();
    batch(Coordinates::Amount)
        .step(&Transfer, 0., &mut n, 1., &[2., 2.])
        .unwrap();
    // a=9, drift=9, concentration noise=6 and 3.
    assert_eq!(x, [15., 17., 18., 14.]);
    assert_eq!(n, [15., 17., 72., 56.]);
}

#[test]
fn seeded_steps_survive_permutation_and_repartition() {
    let mut forward = batch(Coordinates::Concentration);
    let mut reverse = BatchStepper::new(
        &Transfer,
        EM,
        &[17, 4],
        &[4., 1.],
        Coordinates::Concentration,
    )
    .unwrap();
    let mut single =
        BatchStepper::new(&Transfer, EM, &[17], &[4.], Coordinates::Concentration).unwrap();
    let mut x = [30., 8., 10., 1.];
    let mut y = [10., 1., 30., 8.];
    let mut z = [10., 1.];
    for index in 0..10 {
        let t = index as f64 * 0.01;
        forward
            .step_seeded(&Transfer, t, &mut x, 0.01, 42, index)
            .unwrap();
        reverse
            .step_seeded(&Transfer, t, &mut y, 0.01, 42, index)
            .unwrap();
        single
            .step_seeded(&Transfer, t, &mut z, 0.01, 42, index)
            .unwrap();
        assert_eq!(x, [y[2], y[3], y[0], y[1]]);
        assert_eq!(x[2..], z);
    }
    let mut a = [10.; 4];
    let mut b = a;
    let mut native = batch(Coordinates::Native);
    native
        .step_seeded(&Transfer, 0., &mut a, 0.01, 42, 0)
        .unwrap();
    native
        .step_seeded(&Transfer, 0., &mut b, 0.01, 42, 1)
        .unwrap();
    assert_ne!(a[0], a[2]);
    assert_ne!(a, b);
}

#[test]
fn malformed_inputs_and_late_errors_never_partially_commit() {
    for (ids, volumes) in [
        (&[][..], &[][..]),
        (&[1, 1], &[1., 1.]),
        (&[1], &[]),
        (&[1], &[0.]),
        (&[1], &[-1.]),
        (&[1], &[f64::NAN]),
        (&[1], &[f64::INFINITY]),
    ] {
        assert!(BatchStepper::new(&Transfer, EM, ids, volumes, Coordinates::Native).is_err());
    }
    let mut solver = batch(Coordinates::Native);
    let mut x = [30., 8., 10., 1.];
    let initial = x;
    assert!(
        solver
            .step(&Transfer, 0., &mut x[..3], 0.1, &[1., 2.])
            .is_err()
    );
    assert!(solver.step(&Transfer, 0., &mut x, 0.1, &[1.]).is_err());
    assert!(
        solver
            .step(&Transfer, 0., &mut x, 0.1, &[1., f64::NAN])
            .is_err()
    );
    assert!(solver.step_seeded(&Transfer, 0., &mut x, 0., 1, 1).is_err());
    assert_eq!(x, initial);
    x[2] = -1.;
    let err = solver
        .step_seeded(&Transfer, 0., &mut x, 0.1, 1, 1)
        .unwrap_err();
    assert!(err.to_string().contains("element 17"));
    assert_eq!(x, [30., 8., -1., 1.]);
    x = initial;
    let mut clean = initial;
    solver
        .step_seeded(&Transfer, 0., &mut x, 0.1, 1, 1)
        .unwrap();
    batch(Coordinates::Native)
        .step_seeded(&Transfer, 0., &mut clean, 0.1, 1, 1)
        .unwrap();
    assert_eq!(x, clean);
}

#[test]
fn voxstrata_lanes_preserve_graph_nodes_and_reject_negative_results() {
    let mut solver = batch(Coordinates::Concentration);
    let mut x = [30., 8., 10., 1.];
    let mut lanes = [vec![30., 10., 157.], vec![8., 1., 42.]];
    solver
        .step_seeded(&Transfer, 0., &mut x, 0.01, 42, 1)
        .unwrap();
    solver
        .step_voxstrata(&Transfer, 0., &mut lanes, 0.01, 42, 1)
        .unwrap();
    assert_eq!(lanes, [vec![x[0], x[2], 157.], vec![x[1], x[3], 42.]]);
    let before = lanes.clone();
    assert!(
        solver
            .step_voxstrata(&Transfer, 0., &mut lanes, 100., 42, 1)
            .is_err()
    );
    assert_eq!(lanes, before);
    assert!(
        solver
            .step_voxstrata(&Transfer, 0., &mut lanes[..1], 0.01, 42, 1)
            .is_err()
    );
    lanes[1].pop();
    assert!(
        solver
            .step_voxstrata(&Transfer, 0., &mut lanes, 0.01, 42, 1)
            .is_err()
    );
}

struct Decay;
impl SdeSystem for Decay {
    fn dimension(&self) -> usize {
        1
    }
    fn noise_dimension(&self) -> usize {
        0
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = -100. * x[0];
        Ok(())
    }
    fn diffusion(&self, _: f64, _: &[f64], _: &mut [f64]) -> Result<(), Error> {
        unreachable!()
    }
}

#[test]
fn deterministic_implicit_batch_takes_no_increments() {
    let mut solver = BatchStepper::new(
        &Decay,
        Method::DriftImplicitEulerMaruyama,
        &[0, 1],
        &[1., 1.],
        Coordinates::Native,
    )
    .unwrap();
    let mut x = [11., 22.];
    solver.step(&Decay, 0., &mut x, 0.1, &[]).unwrap();
    assert!((x[0] - 1.).abs() < 1e-8 && (x[1] - 2.).abs() < 1e-8);
}

struct Sparse;
impl SdeSystem for Sparse {
    fn dimension(&self) -> usize {
        3
    }
    fn noise_dimension(&self) -> usize {
        2
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.fill(0.);
        Ok(())
    }
    fn diffusion_layout(&self) -> sde_core::DiffusionLayout<'_> {
        sde_core::DiffusionLayout::Csr {
            offsets: &[0, 1, 3, 4],
            channels: &[0, 0, 1, 1],
        }
    }
    fn diffusion(&self, _: f64, _: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.copy_from_slice(&[-1., 1., -1., 1.]);
        Ok(())
    }
}

#[test]
fn sparse_channels_share_a_draw_across_species_and_scale_by_element() {
    let mut solver =
        BatchStepper::new(&Sparse, EM, &[1, 2], &[4., 1.], Coordinates::Concentration).unwrap();
    let mut state = [0.; 6];
    solver
        .step(&Sparse, 0., &mut state, 1., &[2., 6., 4., 5.])
        .unwrap();
    assert_eq!(state, [-1., -2., 3., -4., -1., 5.]);
}
