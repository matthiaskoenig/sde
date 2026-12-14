use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use sde_api::PreparedBatch;

struct Buffers {
    batch: PreparedBatch,
    states: Vec<f64>,
    increments: Vec<f64>,
}

thread_local! {
    static BATCHES: RefCell<BTreeMap<u32, Buffers>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

fn prepare(input: &str) -> Result<String, String> {
    let batch = PreparedBatch::from_json(input)?;
    let total = batch.info().state_len + batch.info().increment_len;
    BATCHES.with_borrow_mut(|batches| {
        if batches.len() >= 32
            || batches
                .values()
                .map(|b| b.states.len() + b.increments.len())
                .sum::<usize>()
                + total
                > 4_000_000
        {
            return Err(
                "prepared batches exceed instance memory limits; release unused batches".into(),
            );
        }
        let handle = NEXT.get();
        NEXT.set(
            handle
                .checked_add(1)
                .ok_or("prepared handle counter exhausted")?,
        );
        let mut info = serde_json::to_value(batch.info()).map_err(|error| error.to_string())?;
        info["handle"] = handle.into();
        let states = batch.initial_states();
        let increments = vec![0.0; batch.info().increment_len];
        batches.insert(
            handle,
            Buffers {
                batch,
                states,
                increments,
            },
        );
        Ok(info.to_string())
    })
}

/// Prepare one local model and fixed element layout, returning its handle and buffer shapes.
#[unsafe(no_mangle)]
pub extern "C" fn sde_prepare(ptr: *const u8, len: usize) -> u32 {
    super::run(ptr, len, prepare)
}

/// Address of a prepared batch's element-major states, or null for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_state_ptr(handle: u32) -> *mut f64 {
    BATCHES.with_borrow_mut(|batches| {
        batches
            .get_mut(&handle)
            .map_or(std::ptr::null_mut(), |b| b.states.as_mut_ptr())
    })
}

/// Number of state values in a prepared batch, or zero for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_state_len(handle: u32) -> usize {
    BATCHES.with_borrow(|batches| batches.get(&handle).map_or(0, |b| b.states.len()))
}

/// Address of element-major Wiener increments, or null for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_increment_ptr(handle: u32) -> *mut f64 {
    BATCHES.with_borrow_mut(|batches| {
        batches
            .get_mut(&handle)
            .map_or(std::ptr::null_mut(), |b| b.increments.as_mut_ptr())
    })
}

/// Number of increment values in a prepared batch, or zero for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_increment_len(handle: u32) -> usize {
    BATCHES.with_borrow(|batches| batches.get(&handle).map_or(0, |b| b.increments.len()))
}

fn advance(handle: u32, time: f64, dt: f64, seeded: Option<(u64, u64)>) -> u32 {
    super::respond(BATCHES.with_borrow_mut(|batches| {
        let b = batches
            .get_mut(&handle)
            .ok_or("invalid or released batch handle")?;
        match seeded {
            Some((seed, index)) => b.batch.step_seeded(time, dt, &mut b.states, seed, index),
            None => b.batch.step(time, dt, &mut b.states, &b.increments),
        }
        .map_err(|error| error.to_string())?;
        Ok(serde_json::json!({"contract":sde_api::CONTRACT,"time":time+dt}).to_string())
    }))
}

/// Advance a prepared batch in place using its caller-filled Wiener buffer.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_step(handle: u32, time: f64, dt: f64) -> u32 {
    advance(handle, time, dt, None)
}

/// Advance with noise keyed by seed, interval index and each stable element ID.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_step_seeded(
    handle: u32,
    time: f64,
    dt: f64,
    seed: u64,
    step_index: u64,
) -> u32 {
    advance(handle, time, dt, Some((seed, step_index)))
}

/// Release a prepared model and its buffers. Released handles cannot address later batches.
#[unsafe(no_mangle)]
pub extern "C" fn sde_batch_release(handle: u32) -> u32 {
    super::respond(BATCHES.with_borrow_mut(|batches| {
        batches
            .remove(&handle)
            .ok_or("invalid or released batch handle")?;
        Ok("{}".into())
    }))
}
