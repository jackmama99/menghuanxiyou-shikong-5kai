//! 把 Win32 游戏窗口和 Reader 组合成一个 SlotIo。

use crate::engine::{IoError, SlotIo};
use crate::native::GameWindow;
use crate::reader::ReaderClient;
use crate::screen::Screen;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CONCURRENT_READERS: usize = 3;

struct ReaderGate {
    available: Mutex<usize>,
    changed: Condvar,
}

struct ReaderPermit<'a> {
    gate: &'a ReaderGate,
}

impl ReaderGate {
    fn new(limit: usize) -> Self {
        Self {
            available: Mutex::new(limit.max(1)),
            changed: Condvar::new(),
        }
    }

    fn acquire(&self, timeout: Duration) -> Option<ReaderPermit<'_>> {
        let deadline = Instant::now() + timeout;
        let mut available = self.available.lock().ok()?;
        while *available == 0 {
            let remaining = deadline.checked_duration_since(Instant::now())?;
            let (next, result) = self.changed.wait_timeout(available, remaining).ok()?;
            available = next;
            if result.timed_out() && *available == 0 {
                return None;
            }
        }
        *available -= 1;
        Some(ReaderPermit { gate: self })
    }
}

impl Drop for ReaderPermit<'_> {
    fn drop(&mut self) {
        if let Ok(mut available) = self.gate.available.lock() {
            *available += 1;
            self.gate.changed.notify_one();
        }
    }
}

fn reader_gate() -> &'static ReaderGate {
    static GATE: OnceLock<ReaderGate> = OnceLock::new();
    GATE.get_or_init(|| ReaderGate::new(MAX_CONCURRENT_READERS))
}

pub struct NativeSlotIo {
    pub window: GameWindow,
    reader_dir: PathBuf,
    reader: Option<ReaderClient>,
}

impl NativeSlotIo {
    pub fn new(window: GameWindow, reader_dir: impl Into<PathBuf>) -> Self {
        Self {
            window,
            reader_dir: reader_dir.into(),
            reader: None,
        }
    }

    fn ensure_reader(&mut self) -> Result<&mut ReaderClient, IoError> {
        if self.reader.is_none() {
            self.reader = Some(
                ReaderClient::start(&self.reader_dir)
                    .map_err(|error| IoError(error.to_string()))?,
            );
        }
        Ok(self.reader.as_mut().expect("reader just initialized"))
    }
}

impl SlotIo for NativeSlotIo {
    fn available(&self) -> bool {
        self.window.is_alive()
    }
    fn availability_issue(&self) -> String {
        "游戏窗口不可用或已卡死".into()
    }

    fn observe(&mut self) -> Result<Option<Screen>, IoError> {
        let _permit = reader_gate()
            .acquire(Duration::from_secs(5))
            .ok_or_else(|| IoError("Reader 识屏拥塞，超过三路并发上限".into()))?;
        let rect = self
            .window
            .client_rect()
            .map_err(|error| IoError(error.to_string()))?;
        let hwnd = self.window.hwnd;
        let reader = self.ensure_reader()?;
        let Some(png) = reader
            .scene(hwnd, rect.width, rect.height)
            .map_err(|error| IoError(error.to_string()))?
        else {
            return Ok(None);
        };
        reader
            .read_png(&png)
            .map(Some)
            .map_err(|error| IoError(error.to_string()))
    }

    fn click(&mut self, x: i32, y: i32) -> Result<(), IoError> {
        self.window
            .post_click(x, y)
            .map_err(|error| IoError(error.to_string()))
    }

    fn shortcut(&mut self, key: u16, alt: bool, ctrl: bool, shift: bool) -> Result<(), IoError> {
        self.window
            .post_shortcut(key, alt, ctrl, shift)
            .map_err(|error| IoError(error.to_string()))
    }

    fn sleep(&mut self, ms: u64) {
        thread::sleep(std::time::Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::ReaderGate;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn reader_gate_limits_concurrent_work_to_three() {
        let gate = Arc::new(ReaderGate::new(3));
        let active = Arc::new(Mutex::new(0usize));
        let peak = Arc::new(Mutex::new(0usize));
        let mut joins = Vec::new();
        for _ in 0..5 {
            let gate = Arc::clone(&gate);
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            joins.push(thread::spawn(move || {
                let _permit = gate.acquire(Duration::from_secs(1)).expect("permit");
                {
                    let mut current = active.lock().unwrap();
                    *current += 1;
                    let mut max = peak.lock().unwrap();
                    *max = (*max).max(*current);
                }
                thread::sleep(Duration::from_millis(20));
                *active.lock().unwrap() -= 1;
            }));
        }
        for join in joins {
            join.join().unwrap();
        }
        assert_eq!(*peak.lock().unwrap(), 3);
    }
}
