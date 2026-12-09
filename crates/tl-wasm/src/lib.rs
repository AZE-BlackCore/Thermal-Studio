//! C ABI for WebView / Node. JSON in, JSON out; no wasm-bindgen.
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use tl_model::ThermalIr;
use tl_model::result::SolveResult;

static LAST_LEN: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn tl_alloc(len: usize) -> *mut u8 {
    let mut boxed = vec![0u8; len].into_boxed_slice();
    let ptr = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    ptr
}

/// # Safety
/// `ptr` must come from `tl_alloc` with the same `len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tl_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    // SAFETY: caller guarantees the allocation came from tl_alloc(len).
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}

#[unsafe(no_mangle)]
pub extern "C" fn tl_last_len() -> usize {
    LAST_LEN.load(Ordering::SeqCst)
}

/// Validate Thermal IR JSON; returns validation report JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tl_validate_json(ptr: *const u8, len: usize) -> *mut u8 {
    let input = read_input(ptr, len);
    respond(move || {
        let ir = ThermalIr::parse(&input)?;
        let report = tl_engine::validation(&ir);
        serde_json::to_string(&report)
            .map_err(|e| tl_core::TlError::invalid(format!("序列化失败: {e}")))
    })
}

/// Solve Thermal IR JSON; returns Result JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tl_solve_json(ptr: *const u8, len: usize) -> *mut u8 {
    let input = read_input(ptr, len);
    respond(move || {
        let ir = ThermalIr::parse(&input)?;
        let out = tl_engine::run(&ir)?.with_display_field()?;
        out.result.to_json_pretty()
    })
}

/// Diagnose Result JSON; returns advice JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tl_advise_json(ptr: *const u8, len: usize) -> *mut u8 {
    let input = read_input(ptr, len);
    respond(move || {
        let result = SolveResult::from_json(&input)?;
        let advice = tl_engine::advise(&result, &tl_engine::AdviceOptions::default());
        serde_json::to_string(&advice)
            .map_err(|e| tl_core::TlError::invalid(format!("序列化失败: {e}")))
    })
}

fn read_input(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    // SAFETY: caller guarantees ptr/len describe readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

fn respond<F>(f: F) -> *mut u8
where
    F: FnOnce() -> tl_core::Result<String> + std::panic::UnwindSafe,
{
    let payload = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(tl_core::TlError::new(
            tl_core::ErrorCode::Internal,
            "内核发生 panic，已拦截",
        ))
    });
    let body = match payload {
        Ok(json) => json,
        Err(error) => serde_json::json!({
            "ok": false,
            "error": {
                "code": error.code.as_str(),
                "message": error.message,
            }
        })
        .to_string(),
    };
    let mut boxed = body.into_bytes().into_boxed_slice();
    LAST_LEN.store(boxed.len(), Ordering::SeqCst);
    let ptr = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    ptr
}

