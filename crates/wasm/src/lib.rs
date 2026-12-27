//! Synchronous UTF-8 JSON ABI. An instance owns one outstanding input and
//! one output. Read the latter before calling another operation.

use std::cell::RefCell;

mod batch;

const MAX_REQUEST: usize = 8 * 1024 * 1024;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Return zero for invalid sizes, failed allocations or a busy instance.
#[unsafe(no_mangle)]
pub extern "C" fn sde_alloc(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        if !(1..=MAX_REQUEST).contains(&len)
            || !input.is_empty()
            || input.try_reserve_exact(len).is_err()
        {
            return std::ptr::null_mut();
        }
        input.resize(len, 0);
        input.as_mut_ptr()
    })
}

/// Release only an exact match for the active allocation.
#[unsafe(no_mangle)]
pub extern "C" fn sde_free(ptr: *const u8, len: usize) {
    INPUT.with_borrow_mut(|input| {
        if input.as_ptr() == ptr && input.len() == len {
            *input = Vec::new();
        }
    });
}

/// Address of the most recent response bytes.
#[unsafe(no_mangle)]
pub extern "C" fn sde_output_ptr() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

/// Length in bytes of the most recent response.
#[unsafe(no_mangle)]
pub extern "C" fn sde_output_len() -> usize {
    OUTPUT.with_borrow(String::len)
}

fn respond(result: Result<String, String>) -> u32 {
    let status = u32::from(result.is_err());
    OUTPUT.set(result.unwrap_or_else(|error| serde_json::json!({ "error": error }).to_string()));
    status
}

fn run(ptr: *const u8, len: usize, operation: fn(&str) -> Result<String, String>) -> u32 {
    OUTPUT.set(String::new());
    respond(INPUT.with_borrow(|input| {
        if input.is_empty() || input.as_ptr() != ptr || input.len() != len {
            return Err("invalid request allocation".into());
        }
        let request = std::str::from_utf8(input).map_err(|error| error.to_string())?;
        operation(request)
    }))
}

/// Simulate a seeded ensemble and store its JSON response.
#[unsafe(no_mangle)]
pub extern "C" fn sde_simulate(ptr: *const u8, len: usize) -> u32 {
    run(ptr, len, sde_api::simulate_json)
}

/// Describe the states and noise channels of a model without simulating it.
#[unsafe(no_mangle)]
pub extern "C" fn sde_model_info(ptr: *const u8, len: usize) -> u32 {
    run(ptr, len, sde_api::model_info_json)
}

/// Advance by one step using caller-provided Wiener increments.
#[unsafe(no_mangle)]
pub extern "C" fn sde_step(ptr: *const u8, len: usize) -> u32 {
    run(ptr, len, sde_api::step_json)
}

/// Return build and protocol metadata.
#[unsafe(no_mangle)]
pub extern "C" fn sde_about() -> u32 {
    respond(Ok(sde_api::about_json()))
}
