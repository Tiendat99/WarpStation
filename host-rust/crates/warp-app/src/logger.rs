//! Lightweight rotating file logger (`app.log`) and panic crash recorder (`crash.log`).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

static LOG_STATE: OnceLock<Mutex<LogWriter>> = OnceLock::new();
static PANIC_HOOK_INIT: Once = Once::new();

struct LogWriter {
    app_log: PathBuf,
    app_log_prev: PathBuf,
    crash_log: PathBuf,
}

impl LogWriter {
    fn append(&self, path: &Path, line: &str) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if path == self.app_log
            && let Ok(meta) = fs::metadata(&self.app_log)
            && meta.len() >= MAX_LOG_BYTES
        {
            let _ = fs::remove_file(&self.app_log_prev);
            let _ = fs::rename(&self.app_log, &self.app_log_prev);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn timestamp_secs() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// Initializes `data/logs/app.log` and installs a process-wide panic hook writing `data/logs/crash.log`.
pub fn init_logging(logs_dir: &Path) {
    let _ = fs::create_dir_all(logs_dir);
    let writer = LogWriter {
        app_log: logs_dir.join("app.log"),
        app_log_prev: logs_dir.join("app.log.1"),
        crash_log: logs_dir.join("crash.log"),
    };
    let crash_path = writer.crash_log.clone();
    let _ = LOG_STATE.set(Mutex::new(writer));

    PANIC_HOOK_INIT.call_once(|| {
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let bt = std::backtrace::Backtrace::force_capture();
            let thread = std::thread::current();
            let thread_name = thread.name().unwrap_or("unnamed");
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "<unknown>".to_string());
            let ts = timestamp_secs();
            let msg = format!(
                "[ts={ts}] PANIC thread={thread_name} location={loc} info={info}\nbacktrace:\n{bt}\n"
            );
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&crash_path)
            {
                let _ = writeln!(f, "{msg}");
            }
            // Use try_lock so panicking while holding LOG_STATE never deadlocks.
            if let Some(mtx) = LOG_STATE.get()
                && let Ok(writer) = mtx.try_lock()
            {
                writer.append(
                    &writer.app_log,
                    &format!("[ts={ts}] [ERROR] PANIC on thread={thread_name} at {loc}: {info}"),
                );
            }
            prev_hook(info);
        }));
    });
}

pub fn log_info(msg: &str) {
    write_line("INFO", msg);
}

pub fn log_warn(msg: &str) {
    write_line("WARN", msg);
}

pub fn log_error(msg: &str) {
    write_line("ERROR", msg);
}

fn write_line(level: &str, msg: &str) {
    let line = format!("[ts={}] [{level}] {msg}", timestamp_secs());
    if let Some(mtx) = LOG_STATE.get()
        && let Ok(writer) = mtx.lock()
    {
        writer.append(&writer.app_log, &line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_appends_and_rotates() {
        let dir = std::env::temp_dir().join(format!("warp_log_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let w = LogWriter {
            app_log: dir.join("app.log"),
            app_log_prev: dir.join("app.log.1"),
            crash_log: dir.join("crash.log"),
        };
        let big_line = "x".repeat(1024 * 1024);
        w.append(&w.app_log, &big_line);
        w.append(&w.app_log, &big_line);
        w.append(&w.app_log, "after rotate");
        assert!(w.app_log_prev.is_file());
        assert!(
            fs::read_to_string(&w.app_log)
                .unwrap()
                .contains("after rotate")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
