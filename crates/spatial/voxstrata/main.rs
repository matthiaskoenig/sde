//! A closed two-voxel CPU transport problem with local chemical Langevin steps.
#[path = "../examples/common/mod.rs"]
mod common;
use common::Transfer;
use contracts::{FieldSpec, Phase, VoxelOptions};
use sde_core::Method;
use sde_spatial::{BatchStepper, Coordinates};
use std::sync::Arc;
use voxel::perfusion::PerfusionSolution;
use voxel::transport::{PhasePlan, Transport, batch::Lanes};
use voxel::{Fractions, Grid, PerfusionProblem, VesselGraph};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let grid = Grid::new([[0.; 3], [20., 10., 10.]], 10.)?;
    let n = grid.len();
    let problem = PerfusionProblem {
        grid,
        face_g: std::array::from_fn(|_| vec![0.; n]),
        held_tag: vec![],
        held: vec![],
        wall_faces: vec![],
        wells: Default::default(),
        graph: VesselGraph {
            nodes: vec![],
            edges: vec![],
            roots: vec![],
            terminals: vec![],
        },
        root_pa: vec![],
        fractions: Fractions::new(&grid, &[], &[], false),
        phase: Phase::Blood,
        volume_source: None,
        bile: None,
    };
    let flow = PerfusionSolution {
        tissue_pa: vec![0.; n].into(),
        node_pa: vec![],
        face_flux: std::array::from_fn(|_| vec![0.; n]),
        edge_flow: vec![],
        held_flow: vec![],
        root_flow: vec![],
        terminal_flow: vec![],
        iterations: 0,
        residual: 0.,
        imbalance: 0.,
        imbalance_tolerance: 0.,
        volume_source: None,
        well_links: None,
    };
    let fields: [FieldSpec; 2] = serde_json::from_str(
        r#"[
        {"id":"a","diffusion":30.0,"porosity":0.15,"advection":false,"initial":1.0,"boundaries":[]},
        {"id":"b","diffusion":30.0,"porosity":0.15,"advection":false,"initial":1.0,"boundaries":[]}
    ]"#,
    )?;
    let dt = 0.01;
    let lanes = Lanes::of(
        &problem,
        &[&fields[0], &fields[1]],
        &VoxelOptions::default(),
        dt,
    )?;
    let plan = Arc::new(PhasePlan::new(&problem, &flow, false)?);
    let mut ids = vec![0; plan.tissue_cells()];
    for v in 0..grid.len() {
        if let Some(cell) = plan.cell_of_voxel(v) {
            ids[cell] = v as u64;
        }
    }
    // One mM in one cubic micrometre corresponds to 602214.076 molecules.
    let volumes: Vec<_> = (0..ids.len())
        .map(|i| plan.storage(i, lanes.lanes[0].porosity) * 602_214.076)
        .collect();
    let mut local = BatchStepper::new(
        &Transfer,
        Method::EulerMaruyama,
        &ids,
        &volumes,
        Coordinates::Concentration,
    )?;
    let mut transport = Transport::new(plan, lanes, 1)?;
    transport.set_state(0, &[3., 1.])?;
    let total = |tr: &Transport| -> Result<f64, voxel::VoxelError> {
        Ok(tr.amounts(0)?.tissue + tr.amounts(1)?.tissue)
    };
    let initial = total(&transport)?;
    for step in 0..10 {
        let t = transport.time();
        let mut state = [transport.state(0)?, transport.state(1)?];
        local.step_voxstrata(&Transfer, t, &mut state, dt, 42, step)?;
        for (k, lane) in state.iter().enumerate() {
            transport.set_state(k, lane)?;
        }
        transport.advance(t + dt)?;
        assert!(transport.state(0)?[0] < state[0][0]);
        assert!((total(&transport)? - initial).abs() < 1e-8 * initial);
    }
    println!(
        "A {:?}, B {:?}, total {} mM um^3",
        transport.state(0)?,
        transport.state(1)?,
        total(&transport)?
    );
    Ok(())
}
