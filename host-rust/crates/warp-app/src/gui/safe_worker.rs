//! Crash-safe background worker & image decode helpers for the GPUI host.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::thread::JoinHandle;

use crate::logger::log_error;

/// Spawns a named background thread guarded by `catch_unwind` so a panic in any
/// optional feature (Steam scan, SGDB art, doctor check, updater) is logged to
/// `crash.log` instead of silently killing the host UI.
pub fn spawn_guarded<F, E>(
    name: &'static str,
    on_panic: E,
    work: F,
) -> std::io::Result<JoinHandle<()>>
where
    F: FnOnce() + Send + 'static,
    E: FnOnce(String) + Send + 'static,
{
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(work)) {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic payload".to_string()
                };
                log_error(&format!("Guarded worker `{name}` panicked: {msg}"));
                on_panic(msg);
            }
        })
}

/// Validates encoded image dimensions and byte budget before allocating a GPU `RenderImage`.
#[must_use]
pub fn validate_image_buffer(width: u32, height: u32, max_dim: u32) -> bool {
    if width == 0 || height == 0 || width > max_dim || height > max_dim {
        return false;
    }
    width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .is_some_and(|bytes| bytes <= 32 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn spawn_guarded_captures_panics_cleanly() {
        let captured = Arc::new(Mutex::new(None));
        let cap_clone = Arc::clone(&captured);
        let handle = spawn_guarded(
            "test-panic-worker",
            move |msg| {
                if let Ok(mut g) = cap_clone.lock() {
                    *g = Some(msg);
                }
            },
            || {
                panic!("boom-test");
            },
        )
        .expect("spawn thread");
        handle.join().expect("thread should exit cleanly");
        assert_eq!(captured.lock().unwrap().as_deref(), Some("boom-test"));
    }

    #[test]
    fn validate_image_buffer_rejects_oversized_or_zero_dimensions() {
        assert!(!validate_image_buffer(0, 100, 2048));
        assert!(!validate_image_buffer(100, 0, 2048));
        assert!(!validate_image_buffer(4096, 4096, 2048));
        assert!(!validate_image_buffer(u32::MAX, 2, u32::MAX));
        assert!(validate_image_buffer(512, 512, 2048));
    }
}
