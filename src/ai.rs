//! AI 决策层。
//!
//! AI 只返回受限动作，真正的窗口输入仍由 Rust 的 SlotRunner 执行。

use crate::engine::Move;
use crate::screen::Screen;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

const MAX_AI_PAYLOAD_BYTES: usize = 256 * 1024;
const MAX_AI_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_TEXT_BYTES: usize = 512;

#[derive(Clone, Debug, Serialize)]
pub struct AiObservation<'a> {
    pub slot: usize,
    pub task: &'a str,
    pub screen: &'a Screen,
    pub previous_action: Option<&'a str>,
    pub instruction: &'a str,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AiAction {
    Tap {
        name: String,
        x: i32,
        y: i32,
    },
    Shortcut {
        name: String,
        key: u16,
        alt: bool,
        ctrl: bool,
        shift: bool,
    },
    Wait {
        ms: u64,
        note: String,
    },
    Finish {
        note: String,
    },
    Fail {
        note: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AiDecision {
    pub action: AiAction,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub confidence: f32,
}

#[derive(Debug)]
pub enum AiError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Invalid(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "AI 进程通信失败：{error}"),
            Self::Json(error) => write!(f, "AI 返回格式错误：{error}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AiError {}
impl From<std::io::Error> for AiError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
impl From<serde_json::Error> for AiError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

pub trait AiPlanner: Send {
    fn decide(&mut self, observation: &AiObservation<'_>) -> Result<AiDecision, AiError>;
}

/// 通过标准输入输出调用外部 AI 适配器。
///
/// 适配器接收一个 JSON 对象，输出一个 `AiDecision` JSON 对象。
/// 这样可以接本地模型、OpenAI 兼容网关或用户自己的 Python/Rust Agent，
/// Rust 主程序无需保存 API key，也不把网络访问和窗口输入混在一起。
pub struct CommandPlanner {
    program: PathBuf,
    args: Vec<String>,
    timeout: Duration,
}

impl CommandPlanner {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            timeout: Duration::from_secs(20),
        }
    }

    pub fn arg(mut self, value: impl Into<String>) -> Self {
        self.args.push(value.into());
        self
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout.clamp(Duration::from_millis(1), Duration::from_secs(120));
        self
    }
}

impl AiPlanner for CommandPlanner {
    fn decide(&mut self, observation: &AiObservation<'_>) -> Result<AiDecision, AiError> {
        let payload = serde_json::to_vec(observation)?;
        if payload.len() > MAX_AI_PAYLOAD_BYTES {
            return Err(AiError::Invalid("AI 输入超过大小上限".into()));
        }
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AiError::Invalid("AI 没有标准输入".into()))?;
        // Writing through a pipe can block forever when an adapter exits early
        // or never reads stdin. Keep it on a helper thread so the same deadline
        // covers process startup, input delivery, and the response wait.
        let (input_tx, input_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let mut stdin = stdin;
                stdin.write_all(&payload)?;
                stdin.write_all(b"\n")?;
                Ok::<(), std::io::Error>(())
            })();
            let _ = input_tx.send(result);
        });
        // 适配器必须在有界时间内返回。Windows 上 Rust 标准库没有跨平台 wait_timeout，
        // 这里使用轮询并在超时后终止子进程，避免 AI 卡死主任务。
        let deadline = std::time::Instant::now() + self.timeout;
        loop {
            match input_rx.try_recv() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AiError::Io(error));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AiError::Invalid("AI 输入线程异常退出".into()));
                }
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(AiError::Invalid(format!("AI 适配器退出码 {status}")));
                }
                break;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AiError::Invalid("AI 决策超时".into()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut output = Vec::new();
        child
            .stdout
            .take()
            .ok_or_else(|| AiError::Invalid("AI 没有标准输出".into()))?
            .take((MAX_AI_OUTPUT_BYTES + 1) as u64)
            .read_to_end(&mut output)?;
        if output.len() > MAX_AI_OUTPUT_BYTES {
            return Err(AiError::Invalid("AI 输出超过大小上限".into()));
        }
        let decision: AiDecision = serde_json::from_slice(&output)?;
        validate_decision(&decision)?;
        Ok(decision)
    }
}

pub fn validate_decision(decision: &AiDecision) -> Result<(), AiError> {
    if !decision.confidence.is_finite() || !(0.0..=1.0).contains(&decision.confidence) {
        return Err(AiError::Invalid("AI 置信度无效".into()));
    }
    validate_text("AI 理由", &decision.reason, MAX_TEXT_BYTES, true)?;
    match &decision.action {
        AiAction::Tap { name, x, y } => {
            validate_text("点击名称", name, 128, false)?;
            if decision.confidence < 0.55 {
                return Err(AiError::Invalid("AI 点击置信度低于安全阈值".into()));
            }
            if !(0..=966).contains(x) || !(0..=737).contains(y) {
                return Err(AiError::Invalid("点击坐标超出安全范围".into()));
            }
        }
        AiAction::Shortcut { name, key, .. } => {
            validate_text("快捷键名称", name, 128, false)?;
            if decision.confidence < 0.55 {
                return Err(AiError::Invalid("AI 快捷键置信度低于安全阈值".into()));
            }
            if !(1..=0xff).contains(key) {
                return Err(AiError::Invalid("快捷键代码无效".into()));
            }
        }
        AiAction::Wait { ms, note } => {
            if *ms > 3500 {
                return Err(AiError::Invalid("AI 等待时间超过上限".into()));
            }
            validate_text("等待说明", note, MAX_TEXT_BYTES, true)?;
        }
        AiAction::Finish { note } => validate_text("完成说明", note, MAX_TEXT_BYTES, true)?,
        AiAction::Fail { note } => validate_text("失败说明", note, MAX_TEXT_BYTES, true)?,
    }
    Ok(())
}

fn validate_text(
    label: &str,
    value: &str,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<(), AiError> {
    if (!allow_empty && value.trim().is_empty())
        || value.len() > max_bytes
        || value.chars().any(char::is_control)
    {
        return Err(AiError::Invalid(format!("{label}无效")));
    }
    Ok(())
}

pub fn to_move(decision: AiDecision) -> Result<Move, AiError> {
    validate_decision(&decision)?;
    Ok(match decision.action {
        AiAction::Tap { name, x, y } => Move::tap(name, x, y),
        AiAction::Shortcut {
            name,
            key,
            alt,
            ctrl,
            shift,
        } => Move::shortcut(name, key, alt, ctrl, shift),
        AiAction::Wait { ms, note } => Move::wait(ms, note),
        AiAction::Finish { note } => Move::finish(note),
        AiAction::Fail { note } => Move::fail(note),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_ai_action() {
        let decision = AiDecision {
            action: AiAction::Tap {
                name: "越界".into(),
                x: 2000,
                y: 20,
            },
            reason: String::new(),
            confidence: 0.9,
        };
        assert!(validate_decision(&decision).is_err());
    }

    #[test]
    fn converts_valid_ai_action() {
        let decision = AiDecision {
            action: AiAction::Shortcut {
                name: "Alt+S".into(),
                key: 0x53,
                alt: true,
                ctrl: false,
                shift: false,
            },
            reason: "战斗中释放法术".into(),
            confidence: 0.92,
        };
        assert!(matches!(
            to_move(decision).unwrap().kind,
            crate::engine::MoveKind::Shortcut
        ));
    }

    #[test]
    fn rejects_boundary_violations_and_unbounded_text() {
        let mut decision = AiDecision {
            action: AiAction::Tap {
                name: "边界".into(),
                x: -1,
                y: 20,
            },
            reason: String::new(),
            confidence: 0.9,
        };
        assert!(validate_decision(&decision).is_err());
        decision.action = AiAction::Shortcut {
            name: "F".into(),
            key: 0x100,
            alt: false,
            ctrl: false,
            shift: false,
        };
        assert!(validate_decision(&decision).is_err());
        decision.action = AiAction::Finish {
            note: "x".repeat(MAX_TEXT_BYTES + 1),
        };
        assert!(validate_decision(&decision).is_err());
    }

    #[test]
    fn rejects_invalid_confidence_and_control_text() {
        let decision = AiDecision {
            action: AiAction::Fail {
                note: "失败\n说明".into(),
            },
            reason: String::new(),
            confidence: 1.1,
        };
        assert!(validate_decision(&decision).is_err());
    }

    #[test]
    fn rejects_low_confidence_input_actions() {
        let decision = AiDecision {
            action: AiAction::Tap {
                name: "活动".into(),
                x: 280,
                y: 51,
            },
            reason: "不确定".into(),
            confidence: 0.54,
        };
        assert!(validate_decision(&decision).is_err());
    }
}
