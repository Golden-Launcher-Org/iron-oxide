
//! Device-loss-safe wrappers around `wgpu::Device::poll`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use wgpu::PollType;

/// The outcome of a guarded poll.
pub enum PollOutcome {
    /// The poll ran normally.
    Completed,
    /// The poll returned a non-fatal error.
    Errored(String),
    /// The GPU device was lost.
    DeviceLost,
}

/// Runs a poll closure while catching panics.
pub fn guarded_poll<E: ToString>(
    f: impl FnOnce() -> Result<(), E>,
) -> PollOutcome {
    let result = catch_unwind(AssertUnwindSafe(f));

    match result {
        Ok(Ok(())) => PollOutcome::Completed,

        Ok(Err(error)) => {
            let message = error.to_string();

            if message.contains("device is lost")
                || message.contains("device lost")
            {
                PollOutcome::DeviceLost
            } else {
                PollOutcome::Errored(message)
            }
        }

        Err(panic) => {
            let message = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    panic.downcast_ref::<&str>().map(|s| s.to_string())
                })
                .unwrap_or_else(|| "unknown panic".into());

            if message.contains("device is lost")
                || message.contains("Validation Error")
            {
                PollOutcome::DeviceLost
            } else {
                PollOutcome::Errored(message)
            }
        }
    }
}

/// Poll helper for the render frame path.
pub fn poll_device(
    device: &wgpu::Device,
    poll_type: PollType,
) -> PollOutcome {
    guarded_poll(|| {
        device.poll(poll_type).map(|_| ())
    })
}
