//! Native SUNDIALS KINSOL implementation of the implicit drift solve.

use sde_core::{Error, ImplicitEquation, NonlinearSolver};
use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;

type Evaluate = unsafe extern "C" fn(*mut c_void, *const f64, *mut f64, c_int) -> c_int;

unsafe extern "C" {
    fn sde_kin_new(n: c_int) -> *mut c_void;
    fn sde_kin_free(workspace: *mut c_void);
    fn sde_kin_solve(
        workspace: *mut c_void,
        z: *mut f64,
        evaluate: Evaluate,
        data: *mut c_void,
    ) -> c_int;
}

/// KINSOL line-search Newton method with a serial dense linear solver.
/// Construct with `Kinsol::default()` and pass to `Stepper::with_solver`.
#[derive(Default)]
pub struct Kinsol {
    workspace: Option<NonNull<c_void>>,
    n: usize,
}

impl Drop for Kinsol {
    fn drop(&mut self) {
        if let Some(workspace) = self.workspace {
            // SAFETY: this object exclusively owns the native allocation.
            unsafe { sde_kin_free(workspace.as_ptr()) };
        }
    }
}

struct Callback<'a, 'b> {
    equation: &'a mut ImplicitEquation<'b>,
    error: Option<Error>,
}

unsafe extern "C" fn evaluate(
    data: *mut c_void,
    x: *const f64,
    out: *mut f64,
    jac: c_int,
) -> c_int {
    // SAFETY: the serial bridge borrows data exclusively during this callback.
    // The vectors have n entries and the disjoint Jacobian buffer has n*n.
    let callback = unsafe { &mut *data.cast::<Callback<'_, '_>>() };
    let n = callback.equation.rhs().len();
    let x = unsafe { std::slice::from_raw_parts(x, n) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, if jac == 0 { n } else { n * n }) };
    let result = catch_unwind(AssertUnwindSafe(|| {
        if jac == 0 {
            callback.equation.residual(x, out)
        } else {
            callback.equation.jacobian(x, out)
        }
    }));
    match result {
        Ok(Ok(())) => return 0,
        Ok(Err(err)) => callback.error = Some(err),
        Err(_) => callback.error = Some(Error::Model("panic in KINSOL callback".into())),
    }
    -1
}

impl NonlinearSolver for Kinsol {
    fn prepare(&mut self, n: usize) -> Result<(), Error> {
        if !(1..=1000).contains(&n) {
            return Err(Error::InvalidConfig(
                "dense KINSOL requires 1 to 1000 states".into(),
            ));
        }
        // SAFETY: n and n*n are positive and fit both int32_t and size_t.
        let workspace = NonNull::new(unsafe { sde_kin_new(n as c_int) })
            .ok_or_else(|| Error::Nonlinear("KINSOL initialization failed".into()))?;
        *self = Self {
            workspace: Some(workspace),
            n,
        };
        Ok(())
    }

    fn solve(&mut self, equation: &mut ImplicitEquation<'_>, z: &mut [f64]) -> Result<(), Error> {
        let workspace = self
            .workspace
            .filter(|_| self.n == z.len() && self.n == equation.rhs().len())
            .ok_or_else(|| Error::InvalidConfig("KINSOL workspace dimension mismatch".into()))?;
        let mut callback = Callback {
            equation,
            error: None,
        };
        // SAFETY: both borrows outlive this synchronous call. The bridge
        // clears its callback pointers before returning and copies z in/out.
        let status = unsafe {
            sde_kin_solve(
                workspace.as_ptr(),
                z.as_mut_ptr(),
                evaluate,
                std::ptr::from_mut(&mut callback).cast(),
            )
        };
        if let Some(error) = callback.error {
            return Err(error);
        }
        if status != 0 {
            return Err(Error::Nonlinear(format!("KINSOL returned {status}")));
        }
        Ok(())
    }
}
