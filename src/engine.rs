//! 有界动作执行器。

use crate::screen::Screen;
use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveKind {
    Tap,
    Shortcut,
    Wait,
    Finish,
    Fail,
}

#[derive(Clone, Debug)]
pub struct Move {
    pub kind: MoveKind,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub key: u16,
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub wait_ms: u64,
    pub note: String,
    pub expect: Option<fn(&Screen) -> bool>,
}

impl Move {
    pub fn tap(name: impl Into<String>, x: i32, y: i32) -> Self {
        Self {
            kind: MoveKind::Tap,
            name: name.into(),
            x,
            y,
            ..Self::base()
        }
    }

    pub fn tap_expect(
        name: impl Into<String>,
        x: i32,
        y: i32,
        expect: fn(&Screen) -> bool,
    ) -> Self {
        Self {
            expect: Some(expect),
            ..Self::tap(name, x, y)
        }
    }

    pub fn shortcut(name: impl Into<String>, key: u16, alt: bool, ctrl: bool, shift: bool) -> Self {
        Self {
            kind: MoveKind::Shortcut,
            name: name.into(),
            key,
            alt,
            ctrl,
            shift,
            ..Self::base()
        }
    }

    pub fn wait(ms: u64, note: impl Into<String>) -> Self {
        Self {
            kind: MoveKind::Wait,
            wait_ms: ms.max(30),
            note: note.into(),
            ..Self::base()
        }
    }

    pub fn finish(note: impl Into<String>) -> Self {
        Self {
            kind: MoveKind::Finish,
            note: note.into(),
            ..Self::base()
        }
    }

    pub fn fail(note: impl Into<String>) -> Self {
        Self {
            kind: MoveKind::Fail,
            note: note.into(),
            ..Self::base()
        }
    }

    fn base() -> Self {
        Self {
            kind: MoveKind::Wait,
            name: String::new(),
            x: 0,
            y: 0,
            key: 0,
            alt: true,
            ctrl: false,
            shift: false,
            wait_ms: 300,
            note: String::new(),
            expect: None,
        }
    }
}

pub trait Task: Send {
    fn name(&self) -> &str;
    fn decide(&mut self, screen: &Screen) -> Option<Move>;
}

#[derive(Debug, Clone)]
pub struct IoError(pub String);

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for IoError {}

pub trait SlotIo: Send {
    fn available(&self) -> bool;
    fn availability_issue(&self) -> String;
    fn observe(&mut self) -> Result<Option<Screen>, IoError>;
    fn click(&mut self, x: i32, y: i32) -> Result<(), IoError>;
    fn shortcut(&mut self, key: u16, alt: bool, ctrl: bool, shift: bool) -> Result<(), IoError>;
    fn sleep(&mut self, ms: u64);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskResult {
    Finished(String),
    Unverified(String),
    TimedOut,
    Stopped,
}

impl fmt::Display for TaskResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Finished(note) => write!(f, "完成 · {note}"),
            Self::Unverified(note) => write!(f, "未核实 · {note}"),
            Self::TimedOut => f.write_str("超时"),
            Self::Stopped => f.write_str("已停止"),
        }
    }
}

pub struct SlotRunner {
    pub change_wait: Duration,
    pub poll: Duration,
    pub max_same_tap: u32,
    pub log: Box<dyn FnMut(String) + Send>,
}

impl Default for SlotRunner {
    fn default() -> Self {
        Self {
            change_wait: Duration::from_millis(3500),
            poll: Duration::from_millis(300),
            max_same_tap: 3,
            log: Box::new(|_| {}),
        }
    }
}

impl SlotRunner {
    pub fn run(
        &mut self,
        io: &mut dyn SlotIo,
        task: &mut dyn Task,
        stop: &dyn Fn() -> bool,
        max_seconds: u64,
    ) -> TaskResult {
        let started = Instant::now();
        let mut taps: HashMap<String, u32> = HashMap::new();
        let mut fingerprint = String::new();
        // Public tuning fields are intentionally configurable, but zero values
        // must not create a tight poll loop or make the first action impossible.
        let max_same_tap = self.max_same_tap.max(1);
        let poll_ms = self.poll.as_millis().max(1) as u64;
        while !stop() {
            if started.elapsed() > Duration::from_secs(max_seconds) {
                return TaskResult::TimedOut;
            }
            if !io.available() {
                return TaskResult::Unverified(io.availability_issue());
            }
            let Some(screen) = (match io.observe() {
                Ok(value) => value,
                Err(error) => return TaskResult::Unverified(error.to_string()),
            }) else {
                io.sleep(400);
                continue;
            };
            if stop() {
                return TaskResult::Stopped;
            }
            let Some(movement) = task.decide(&screen) else {
                io.sleep(300);
                continue;
            };
            match movement.kind {
                MoveKind::Finish => return TaskResult::Finished(movement.note),
                MoveKind::Fail => return TaskResult::Unverified(movement.note),
                MoveKind::Wait => {
                    io.sleep(movement.wait_ms);
                    continue;
                }
                MoveKind::Tap | MoveKind::Shortcut => {}
            }

            let current = screen.fingerprint();
            if fingerprint != current {
                fingerprint = current.clone();
                taps.clear();
            }
            let key = format!("{}@{},{}", movement.name, movement.x, movement.y);
            let count = taps.entry(key.clone()).or_insert(0);
            if *count >= max_same_tap {
                return TaskResult::Unverified(format!("连续 {} 次点击没生效：{}", count, key));
            }
            *count += 1;
            if stop() {
                return TaskResult::Stopped;
            }
            let action_result = match movement.kind {
                MoveKind::Shortcut => {
                    (self.log)(format!("后台快捷键 {}", movement.name));
                    io.shortcut(movement.key, movement.alt, movement.ctrl, movement.shift)
                }
                MoveKind::Tap => {
                    (self.log)(format!(
                        "点击 {} ({},{})",
                        movement.name, movement.x, movement.y
                    ));
                    io.click(movement.x, movement.y)
                }
                _ => Ok(()),
            };
            if let Err(error) = action_result {
                return TaskResult::Unverified(error.to_string());
            }

            let deadline = Instant::now() + self.change_wait;
            let mut changed = false;
            while !stop() && Instant::now() < deadline {
                io.sleep(poll_ms);
                let next = match io.observe() {
                    Ok(value) => value,
                    Err(error) => return TaskResult::Unverified(error.to_string()),
                };
                let Some(next) = next else { continue };
                if movement
                    .expect
                    .map_or(next.fingerprint() != current, |expect| expect(&next))
                {
                    changed = true;
                    break;
                }
            }
            if stop() {
                return TaskResult::Stopped;
            }
            if !changed {
                (self.log)(format!("画面未变（{}）→ 重读后重试", movement.name));
            }
        }
        TaskResult::Stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Screen;
    use std::collections::VecDeque;

    struct FakeIo {
        screen: Screen,
        next: Option<Screen>,
        clicks: usize,
        shortcuts: usize,
        sleeps: usize,
        available: bool,
    }

    impl SlotIo for FakeIo {
        fn available(&self) -> bool {
            self.available
        }
        fn availability_issue(&self) -> String {
            "测试窗口不可用".into()
        }
        fn observe(&mut self) -> Result<Option<Screen>, IoError> {
            Ok(Some(self.screen.clone()))
        }
        fn click(&mut self, _: i32, _: i32) -> Result<(), IoError> {
            self.clicks += 1;
            if let Some(next) = self.next.take() {
                self.screen = next;
            }
            Ok(())
        }
        fn shortcut(&mut self, _: u16, _: bool, _: bool, _: bool) -> Result<(), IoError> {
            self.shortcuts += 1;
            if let Some(next) = self.next.take() {
                self.screen = next;
            }
            Ok(())
        }
        fn sleep(&mut self, _: u64) {
            self.sleeps += 1;
        }
    }

    struct Script {
        moves: VecDeque<Move>,
    }
    impl Task for Script {
        fn name(&self) -> &str {
            "脚本任务"
        }
        fn decide(&mut self, _: &Screen) -> Option<Move> {
            self.moves.pop_front()
        }
    }

    #[test]
    fn finishes_after_a_changed_screen() {
        let start = Screen {
            tag: "MAP".into(),
            ..Default::default()
        };
        let changed = Screen {
            tag: "LIST".into(),
            ..Default::default()
        };
        let mut io = FakeIo {
            screen: start,
            next: Some(changed),
            clicks: 0,
            shortcuts: 0,
            sleeps: 0,
            available: true,
        };
        let mut task = Script {
            moves: VecDeque::from([Move::tap("活动", 280, 51), Move::finish("好")]),
        };
        let mut runner = SlotRunner {
            change_wait: Duration::from_millis(20),
            poll: Duration::from_millis(1),
            ..Default::default()
        };
        assert_eq!(
            runner.run(&mut io, &mut task, &|| false, 2),
            TaskResult::Finished("好".into())
        );
        assert_eq!(io.clicks, 1);
    }

    #[test]
    fn stops_after_three_same_taps() {
        let start = Screen {
            tag: "MAP".into(),
            ..Default::default()
        };
        let mut io = FakeIo {
            screen: start,
            next: None,
            clicks: 0,
            shortcuts: 0,
            sleeps: 0,
            available: true,
        };
        let mut task = Script {
            moves: VecDeque::from([
                Move::tap("活动", 280, 51),
                Move::tap("活动", 280, 51),
                Move::tap("活动", 280, 51),
                Move::tap("活动", 280, 51),
            ]),
        };
        let mut runner = SlotRunner {
            change_wait: Duration::from_millis(1),
            poll: Duration::from_millis(1),
            ..Default::default()
        };
        let result = runner.run(&mut io, &mut task, &|| false, 2);
        assert!(matches!(result, TaskResult::Unverified(_)));
        assert_eq!(io.clicks, 3);
    }

    #[test]
    fn zero_poll_and_limit_still_execute_one_safe_attempt() {
        let start = Screen {
            tag: "MAP".into(),
            ..Default::default()
        };
        let mut io = FakeIo {
            screen: start,
            next: None,
            clicks: 0,
            shortcuts: 0,
            sleeps: 0,
            available: true,
        };
        let mut task = Script {
            moves: VecDeque::from([Move::tap("活动", 280, 51)]),
        };
        let mut runner = SlotRunner {
            change_wait: Duration::from_millis(1),
            poll: Duration::ZERO,
            max_same_tap: 0,
            ..Default::default()
        };
        let result = runner.run(&mut io, &mut task, &|| false, 2);
        assert!(matches!(
            result,
            TaskResult::Stopped | TaskResult::TimedOut | TaskResult::Unverified(_)
        ));
        assert_eq!(io.clicks, 1);
        assert!(io.sleeps > 0);
    }
}
