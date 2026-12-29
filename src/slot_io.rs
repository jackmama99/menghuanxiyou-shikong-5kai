//! 把 Win32 游戏窗口和 Reader 组合成一个 SlotIo。

use crate::engine::{IoError, SlotIo};
use crate::native::GameWindow;
use crate::reader::ReaderClient;
use crate::screen::Screen;
use std::path::PathBuf;
use std::thread;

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
