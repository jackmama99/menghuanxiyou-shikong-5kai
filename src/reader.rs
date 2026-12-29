//! Reader 子进程协议客户端，带有独立 stdout 线程和有界回包等待。

use crate::screen::Screen;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[derive(Debug)]
pub enum ReaderError {
    Io(io::Error),
    Protocol(String),
    Timeout,
    Json(serde_json::Error),
}
impl std::fmt::Display for ReaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "Reader IO 失败：{e}"),
            Self::Protocol(s) => f.write_str(s),
            Self::Timeout => f.write_str("Reader 回包超时"),
            Self::Json(e) => write!(f, "Reader 画面 JSON 错误：{e}"),
        }
    }
}
impl std::error::Error for ReaderError {}
impl From<io::Error> for ReaderError {
    fn from(v: io::Error) -> Self {
        Self::Io(v)
    }
}
impl From<serde_json::Error> for ReaderError {
    fn from(v: serde_json::Error) -> Self {
        Self::Json(v)
    }
}

pub struct ReaderClient {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<io::Result<String>>,
    timeout: Duration,
}
impl ReaderClient {
    pub fn default_directory(base: &Path) -> Option<PathBuf> {
        if let Ok(value) = std::env::var("WUJI30_READER") {
            let p = PathBuf::from(value);
            if p.join("python.exe").is_file() {
                return Some(p);
            }
        }
        let local = base.join("Reader").join("_internal");
        local.join("python.exe").is_file().then_some(local)
    }
    pub fn start(directory: impl AsRef<Path>) -> Result<Self, ReaderError> {
        let directory = directory.as_ref();
        let python = directory.join("python.exe");
        if !python.is_file() {
            return Err(ReaderError::Protocol(format!(
                "找不到 Reader Python：{}",
                python.display()
            )));
        }
        let mut child = Command::new(python)
            .args(["-I", "-B", "-u", "quiz_engine.py"])
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("OPENBLAS_NUM_THREADS", "1")
            .env("DREAMTILE_OCR_PROVIDER", "auto")
            .env("DREAMTILE_GPU_DEVICE", "0")
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ReaderError::Protocol("Reader 没有标准输入".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ReaderError::Protocol("Reader 没有标准输出".into()))?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("wuji-reader-lines".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })
            .map_err(ReaderError::Io)?;
        let client = Self {
            child,
            stdin,
            lines: rx,
            timeout: Duration::from_secs(20),
        };
        if client.receive(Duration::from_secs(30))?.trim() != "READY" {
            return Err(ReaderError::Protocol("Reader 启动应答不是 READY".into()));
        }
        Ok(client)
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout.clamp(Duration::from_millis(100), Duration::from_secs(120));
        self
    }
    fn receive(&self, timeout: Duration) -> Result<String, ReaderError> {
        match self.lines.recv_timeout(timeout) {
            Ok(Ok(s)) => Ok(s),
            Ok(Err(e)) => Err(ReaderError::Io(e)),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(ReaderError::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(ReaderError::Protocol("Reader 已退出".into()))
            }
        }
    }
    fn exchange(&mut self, request: &str, timeout: Duration) -> Result<String, ReaderError> {
        self.stdin.write_all(request.as_bytes())?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()?;
        self.receive(timeout)
    }
    pub fn scene(
        &mut self,
        hwnd: isize,
        width: i32,
        height: i32,
    ) -> Result<Option<Vec<u8>>, ReaderError> {
        let reply = self.exchange(&format!("SCENE {hwnd} {width} {height} -"), self.timeout)?;
        if reply == "WAIT" || reply == "BLOCK" {
            return Ok(None);
        };
        let Some(encoded) = reply.strip_prefix("FRAME ") else {
            return Err(ReaderError::Protocol(format!("SCENE 应答异常：{reply}")));
        };
        Ok(Some(base64_decode(encoded).ok_or_else(|| {
            ReaderError::Protocol("FRAME 不是有效 base64".into())
        })?))
    }
    pub fn read_png(&mut self, png: &[u8]) -> Result<Screen, ReaderError> {
        let reply = self.exchange(&format!("D {}", base64_encode(png)), self.timeout)?;
        if reply.is_empty() || reply == "ERROR" {
            return Err(ReaderError::Protocol("Reader 未能识别图片".into()));
        }
        let json = base64_decode(&reply)
            .ok_or_else(|| ReaderError::Protocol("D 应答不是有效 base64".into()))?;
        Screen::parse(&String::from_utf8_lossy(&json)).map_err(ReaderError::Json)
    }
    pub fn release(&mut self) {
        let _ = self.exchange("RELEASE", Duration::from_secs(3));
    }
}
impl Drop for ReaderClient {
    fn drop(&mut self) {
        self.release();
        let _ = self.stdin.flush();
        if let Ok(Some(_)) = self.child.try_wait() {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < input.len() {
        let a = input[i] as u32;
        let b = input.get(i + 1).copied().unwrap_or(0) as u32;
        let c = input.get(i + 2).copied().unwrap_or(0) as u32;
        let n = (a << 16) | (b << 8) | c;
        out.push(BASE64[((n >> 18) & 63) as usize] as char);
        out.push(BASE64[((n >> 12) & 63) as usize] as char);
        out.push(if i + 1 < input.len() {
            BASE64[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < input.len() {
            BASE64[(n & 63) as usize] as char
        } else {
            '='
        });
        i += 3
    }
    out
}
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let val = |b: u8| -> Option<u32> {
            Some(match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => 0,
                _ => return None,
            } as u32)
        };
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c = val(chunk[2])?;
        let d = val(chunk[3])?;
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((n >> 16) as u8);
        if chunk[2] != b'=' {
            out.push((n >> 8) as u8)
        }
        if chunk[3] != b'=' {
            out.push(n as u8)
        }
    }
    Some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_roundtrip() {
        for value in [b"".as_slice(), b"abc", b"hello rust ai", "中文".as_bytes()] {
            assert_eq!(base64_decode(&base64_encode(value)).unwrap(), value)
        }
    }
}
