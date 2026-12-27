//! Array output at selected times: equivalence to the ensemble, blocks and threads.

use sde_core::{
    ArrayOptions, Error, Interpretation, Method, Newton, NoiseStream, SdeSystem, SimulationOptions,
    Stepper, simulate, simulate_array, simulate_array_parallel,
};

/// Two coupled states with state-dependent noise on separate channels.
struct Pair;

impl SdeSystem for Pair {
    fn dimension(&self) -> usize {
        2
    }
    fn noise_dimension(&self) -> usize {
        2
    }
    fn interpretation(&self) -> Interpretation {
        Interpretation::Ito
    }
    fn drift(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out[0] = 1.0 - x[0];
        out[1] = x[0] - 0.5 * x[1];
        Ok(())
    }
    fn diffusion(&self, _: f64, x: &[f64], out: &mut [f64]) -> Result<(), Error> {
        out.copy_from_slice(&[0.3, 0.0, 0.0, 0.2 * x[1]]);
        Ok(())
    }
}

const INITIAL: [f64; 2] = [0.5, 2.0];

fn options(times: &[f64], dt: f64, first_trajectory: u64, trajectories: usize) -> ArrayOptions {
    ArrayOptions {
        times: times.to_vec(),
        dt,
        trajectories,
        first_trajectory,
        seed: 11,
        ..Default::default()
    }
}

fn array(options: &ArrayOptions, variables: &[usize]) -> Result<Vec<f64>, Error> {
    let mut out = vec![f64::NAN; options.trajectories * variables.len() * options.times.len()];
    simulate_array(
        &Pair,
        &INITIAL,
        options,
        variables,
        Newton::default(),
        &mut out,
    )?;
    Ok(out)
}

#[test]
fn equals_ensemble_paths_on_its_grid_in_requested_variable_order() {
    let ensemble = SimulationOptions {
        t_end: 1.0,
        dt: 0.01,
        trajectories: 5,
        seed: 11,
        ..Default::default()
    };
    let reference = simulate(&Pair, &INITIAL, &ensemble).unwrap();
    let times = &reference.times;
    let out = array(&options(times, 0.01, 0, 5), &[1, 0]).unwrap();
    for (trajectory, path) in reference.paths.iter().enumerate() {
        for (sample, state) in path.iter().enumerate() {
            for (row, variable) in [1, 0].into_iter().enumerate() {
                let value = out[(trajectory * 2 + row) * times.len() + sample];
                assert_eq!(value.to_bits(), state[variable].to_bits());
            }
        }
    }
}

#[test]
fn output_times_on_a_decimal_grid_take_no_extra_step() {
    // 2.01 - 2.0 is not 0.01 in binary: the count of steps must absorb the roundoff of
    // the difference, or an extra tiny step shifts the noise stream from there on.
    for dt in [0.01, 0.05, 0.3] {
        let ensemble = SimulationOptions {
            t_end: 10.0,
            dt,
            trajectories: 2,
            seed: 11,
            ..Default::default()
        };
        let reference = simulate(&Pair, &INITIAL, &ensemble).unwrap();
        let times = &reference.times;
        let out = array(&options(times, dt, 0, 2), &[0, 1]).unwrap();
        for (trajectory, path) in reference.paths.iter().enumerate() {
            for (sample, state) in path.iter().enumerate() {
                for variable in 0..2 {
                    let value = out[(trajectory * 2 + variable) * times.len() + sample];
                    assert_eq!(
                        value.to_bits(),
                        state[variable].to_bits(),
                        "dt {dt}, time {}",
                        times[sample]
                    );
                }
            }
        }
    }
}

#[test]
fn output_times_do_not_change_the_integration_grid() {
    // Steps of 0.25 are exact in binary, so both requests take identical steps.
    let ensemble = SimulationOptions {
        t_end: 1.0,
        dt: 0.25,
        trajectories: 3,
        seed: 11,
        ..Default::default()
    };
    let reference = simulate(&Pair, &INITIAL, &ensemble).unwrap();
    let out = array(&options(&[0.5, 1.0], 0.25, 0, 3), &[0]).unwrap();
    for (trajectory, path) in reference.paths.iter().enumerate() {
        assert_eq!(out[trajectory * 2].to_bits(), path[2][0].to_bits());
        assert_eq!(out[trajectory * 2 + 1].to_bits(), path[4][0].to_bits());
    }
}

#[test]
fn shortens_the_last_step_before_an_output_time() {
    let out = array(&options(&[0.0, 0.3], 0.25, 4, 1), &[0, 1]).unwrap();
    let mut stepper = Stepper::new(&Pair, Method::EulerMaruyama).unwrap();
    let mut stream = NoiseStream::new(11, 4);
    let mut state = INITIAL;
    let mut increments = [0.0; 2];
    for (t, h) in [(0.0, 0.25), (0.25, 0.3 - 0.25)] {
        stream.fill(h, &mut increments).unwrap();
        stepper.step(&Pair, t, &mut state, h, &increments).unwrap();
    }
    assert_eq!(out, [INITIAL[0], state[0], INITIAL[1], state[1]]);
}

#[test]
fn a_block_equals_the_same_trajectories_of_one_request() {
    let times = [0.1, 0.35, 2.0];
    let all = array(&options(&times, 0.01, 0, 40), &[0, 1]).unwrap();
    let stride = 2 * times.len();
    for (first, count) in [(0, 13), (13, 27), (39, 1)] {
        let block = array(&options(&times, 0.01, first, count), &[0, 1]).unwrap();
        let start = first as usize * stride;
        assert!(
            block
                .iter()
                .zip(&all[start..])
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(block.len(), count * stride);
    }
}

#[test]
fn threads_do_not_change_the_result() {
    let times = [0.1, 0.35, 2.0];
    let request = options(&times, 0.01, 7, 23);
    let serial = array(&request, &[1]).unwrap();
    for threads in [1, 2, 5, 23, 64] {
        let mut out = vec![f64::NAN; serial.len()];
        simulate_array_parallel(&request, 1, threads, &mut out, |part, block| {
            simulate_array(&Pair, &INITIAL, part, &[1], Newton::default(), block)
        })
        .unwrap();
        assert!(
            out.iter()
                .zip(&serial)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }
}

#[test]
fn rejects_invalid_requests() {
    for (request, variables) in [
        (options(&[], 0.01, 0, 1), vec![0]),
        (options(&[1.0], 0.01, 0, 1), vec![]),
        (options(&[1.0], 0.01, 0, 1), vec![2]),
        (options(&[1.0], 0.01, 0, 0), vec![0]),
        (options(&[1.0], 0.01, u64::MAX, 2), vec![0]),
        (options(&[1.0, 1.0], 0.01, 0, 1), vec![0]),
        (options(&[2.0, 1.0], 0.01, 0, 1), vec![0]),
        (options(&[-1.0], 0.01, 0, 1), vec![0]),
        (options(&[f64::NAN], 0.01, 0, 1), vec![0]),
        (options(&[1.0], 0.0, 0, 1), vec![0]),
        (options(&[1.0], 1e-7, 0, 1), vec![0]),
    ] {
        let mut out = vec![0.0; request.trajectories * variables.len() * request.times.len()];
        let result = simulate_array(
            &Pair,
            &INITIAL,
            &request,
            &variables,
            Newton::default(),
            &mut out,
        );
        assert!(
            matches!(result, Err(Error::InvalidConfig(_))),
            "{request:?}"
        );
    }
    let request = options(&[1.0], 0.01, 0, 2);
    let mut short = [0.0];
    let result = simulate_array(
        &Pair,
        &INITIAL,
        &request,
        &[0],
        Newton::default(),
        &mut short,
    );
    assert!(matches!(result, Err(Error::InvalidConfig(_))));
    let mut out = [0.0; 2];
    let result = simulate_array_parallel(&request, 1, 0, &mut out, |_, _| Ok(()));
    assert!(matches!(result, Err(Error::InvalidConfig(_))));
}
