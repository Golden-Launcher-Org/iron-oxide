//! Device-loss-safe wrappers around `wgpu::Device::poll`.
//!
//! On some Android GPU drivers (Mali-G57 / Unisoc observed on the Infinix
//! Hot 30i), the device is lost spuriously during the first non-trivial UI
//! draw after launch. wgpu's `Device::poll` then panics via
//! `handle_error_fatal` ("Parent device is lost"), which kills the whole
//! app ~1 second after any interaction.
//!
//! These wrappers catch that panic at our call sites. A lost device sets
//! `suspended`, which the frame loop already respects (it stops rendering
//! until the surface is recreated), so the app stays alive instead of dying.

use std::panic::{catch_unwind, AssertUnwindSafe};
use wgpu::PollType;

/// The outcome of a guarded poll.
pub enum PollOutcome {
    /// The poll ran normally.
    Completed,
    /// The poll ran but returned an error (e.g. timeout) — non-fatal.
    Errored(String),
    /// The GPU device was lost mid-poll (the driver reset). The renderer
    /// must suspend; the surface/device needs recreation to resume.
    DeviceLost,
}

/// Runs `f` (a poll closure) catching the wgpu device-loss panic.
pub fn guarded_poll(f: impl FnOnce() -> Result<(), wgpu::Error>) -> PollOutcome {
    let result = catch_unwind(AssertUnwindSafe(f));
    match result {
        Ok(Ok(())) => PollOutcome::Completed,
        Ok(Err(error)) => {
            let text = error.to_string();
            if text.contains("device is lost") || text.contains("device lost") {
                PollOutcome::DeviceLost
            } else {
                PollOutcome::Errored(text)
            }
        }
        Err(panic) => {
            let message = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "unknown panic".into());
            if message.contains("device is lost") || message.contains("Validation Error") {
                PollOutcome::DeviceLost
            } else {
                PollOutcome::Errored(message)
            }
        }
    }
}

/// Poll helper for the render frame path: never panics on device loss.
/// Returns `DeviceLost` when the caller should suspend the renderer.
pub fn poll_device(device: &wgpu::Device, poll_type: PollType) -> PollOutcome {
    guarded_poll(|| {
        device
            .poll(poll_type)
            .map(|_| ())
            .map_err(|e| wgpu::Error::from(format!("{e}")))
    })
}
