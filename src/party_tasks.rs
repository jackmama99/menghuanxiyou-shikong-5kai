//! 队伍状态读取与安全释放基础状态机。
//!
//! 该模块只使用已经读出的 OCR 文字。它可以请求“本号退出队伍”，
//! 但不会创建队伍、邀请、踢人、解散队伍、转让队长、交易或支付。
//! 这些动作一旦出现在画面中就返回 `MoveKind::Fail`，交给人工处理。

use crate::engine::{Move, Task};
use crate::screen::{Screen, Word};

const MIN_TEXT_CONFIDENCE: i32 = 880;

/// 队伍画面的只读判断结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyStatus {
    /// 没有足够的队伍证据。
    Unknown,
    /// 只看到队伍列表入口或列表标题，尚未确认成员。
    TeamList,
    /// 已看到本号可用的退出队伍按钮。
    InParty,
    /// 已看到创建队伍按钮，通常表示当前是单人。
    CanCreateTeam,
    /// 画面明确写出已经退队或单人地图。
    Solo,
    /// 画面含有需要人工处理的危险操作。
    Blocked,
}

/// 一次 OCR 画面的队伍只读快照。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyObservation {
    pub status: PartyStatus,
    pub evidence: Vec<String>,
    pub confidence: i32,
}

impl PartyObservation {
    pub fn is_solo(&self) -> bool {
        matches!(self.status, PartyStatus::Solo | PartyStatus::CanCreateTeam)
    }

    pub fn is_blocked(&self) -> bool {
        self.status == PartyStatus::Blocked
    }
}

/// 读取队伍相关的明确 OCR 证据，不执行任何动作。
pub fn observe_party(screen: &Screen) -> PartyObservation {
    if let Some(reason) = blocked_reason(screen) {
        return PartyObservation {
            status: PartyStatus::Blocked,
            evidence: vec![reason.to_owned()],
            confidence: strongest_confidence(screen, reason),
        };
    }

    let mut evidence = Vec::new();
    let mut confidence = 0;
    for label in [
        "已退队",
        "已离队",
        "单人地图",
        "创建队伍",
        "退出队伍",
        "队伍列表",
        "队伍",
    ] {
        for word in matching_words(screen, label) {
            evidence.push(word.t.trim().to_owned());
            confidence = confidence.max(word.p);
        }
    }
    evidence.sort();
    evidence.dedup();

    let has_solo_marker =
        has_exact(screen, "已退队") || has_exact(screen, "已离队") || has_exact(screen, "单人地图");
    let has_create = has_exact(screen, "创建队伍");
    let has_exit = has_exact(screen, "退出队伍");
    let has_list = has_exact(screen, "队伍列表");

    let status = if has_solo_marker {
        PartyStatus::Solo
    } else if has_create && !has_exit {
        PartyStatus::CanCreateTeam
    } else if has_exit {
        PartyStatus::InParty
    } else if has_list {
        PartyStatus::TeamList
    } else {
        PartyStatus::Unknown
    };

    PartyObservation {
        status,
        evidence,
        confidence,
    }
}

/// 只读队伍状态的别名，便于调用方按“状态”命名使用。
pub type PartyState = PartyStatus;

/// 负责“核实单人并安全退出本号”的有限状态机。
#[derive(Debug, Clone)]
pub struct PartyTask {
    stable_fingerprint: String,
    stable_reads: u8,
    solo_reads: u8,
    exit_sent: bool,
    status: PartyStatus,
}

impl Default for PartyTask {
    fn default() -> Self {
        Self::new()
    }
}

impl PartyTask {
    pub fn new() -> Self {
        Self {
            stable_fingerprint: String::new(),
            stable_reads: 0,
            solo_reads: 0,
            exit_sent: false,
            status: PartyStatus::Unknown,
        }
    }

    pub fn status(&self) -> PartyStatus {
        self.status
    }

    pub fn exit_sent(&self) -> bool {
        self.exit_sent
    }

    /// 执行一次离线 OCR 决策。
    pub fn decide(&mut self, screen: &Screen) -> Option<Move> {
        let observation = observe_party(screen);
        self.status = observation.status;

        if observation.is_blocked() {
            return Some(Move::fail(format!(
                "队伍安全门停止：{}",
                observation
                    .evidence
                    .first()
                    .map(String::as_str)
                    .unwrap_or("危险队伍操作")
            )));
        }

        let fingerprint = screen.fingerprint();
        self.update_stability(&fingerprint);

        if observation.status == PartyStatus::Solo {
            self.solo_reads = self.solo_reads.saturating_add(1);
            if self.solo_reads >= 2 {
                return Some(Move::finish("已确认已退队，当前为单人状态"));
            }
            return Some(Move::wait(350, "复核已退队或单人地图"));
        }
        self.solo_reads = 0;

        if observation.status == PartyStatus::CanCreateTeam {
            if self.stable_reads >= 2 {
                return Some(Move::finish("已确认创建队伍按钮，当前为单人状态"));
            }
            return Some(Move::wait(350, "复核创建队伍按钮"));
        }

        if observation.status == PartyStatus::InParty {
            // 创建队伍与退出队伍同时出现通常是菜单残影或冲突画面，
            // 不在无法确定本号上下文时点击任何按钮。
            if has_exact(screen, "创建队伍") {
                return Some(Move::wait(
                    450,
                    "创建队伍和退出队伍同时出现，等待队伍菜单稳定",
                ));
            }
            let Some(exit) = exact_word(screen, "退出队伍") else {
                return Some(Move::wait(450, "等待清晰的本号退出队伍按钮"));
            };
            if self.exit_sent {
                return Some(Move::wait(500, "已请求本号退出，等待单人状态回执"));
            }
            if self.stable_reads < 2 {
                return Some(Move::wait(350, "复核退出队伍按钮，避免 OCR 误点"));
            }
            self.exit_sent = true;
            return Some(Move::tap_expect("退出队伍", exit.x, exit.y, is_solo_frame));
        }

        if observation.status == PartyStatus::TeamList {
            return Some(Move::wait(450, "队伍列表已读到，等待成员状态或单人回执"));
        }

        Some(Move::wait(500, "等待队伍或单人状态文字"))
    }

    fn update_stability(&mut self, fingerprint: &str) {
        if self.stable_fingerprint == fingerprint {
            self.stable_reads = self.stable_reads.saturating_add(1);
        } else {
            self.stable_fingerprint = fingerprint.to_owned();
            self.stable_reads = 1;
        }
    }
}

impl Task for PartyTask {
    fn name(&self) -> &str {
        "队伍释放"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        PartyTask::decide(self, screen)
    }
}

/// 与旧版 TeamRelease 对应的公开名称。基础版本只负责本号安全退出。
pub type TeamReleaseTask = PartyTask;

fn matching_words<'a>(screen: &'a Screen, label: &'a str) -> impl Iterator<Item = &'a Word> + 'a {
    screen
        .words
        .iter()
        .filter(move |word| word.p >= MIN_TEXT_CONFIDENCE && word.t.trim() == label)
}

fn exact_word<'a>(screen: &'a Screen, label: &'a str) -> Option<&'a Word> {
    matching_words(screen, label).max_by_key(|word| word.p)
}

fn has_exact(screen: &Screen, label: &str) -> bool {
    exact_word(screen, label).is_some()
}

fn strongest_confidence(screen: &Screen, reason: &str) -> i32 {
    screen
        .words
        .iter()
        .filter(|word| word.p >= MIN_TEXT_CONFIDENCE && word.t.contains(reason))
        .map(|word| word.p)
        .max()
        .unwrap_or(MIN_TEXT_CONFIDENCE)
}

fn blocked_reason(screen: &Screen) -> Option<&'static str> {
    const BLOCKED: &[(&str, &str)] = &[
        ("解散队伍", "解散队伍"),
        ("队伍解散", "队伍解散"),
        ("踢出队伍", "踢出队伍"),
        ("踢人", "踢人"),
        ("请离队伍", "请离队伍"),
        ("邀请入队", "邀请入队"),
        ("邀请组队", "邀请组队"),
        ("邀请", "邀请"),
        ("队长转让", "队长转让"),
        ("转让队长", "转让队长"),
        ("升为队长", "升为队长"),
        ("交易", "交易"),
        ("支付", "支付"),
        ("付款", "付款"),
        ("充值", "充值"),
        ("验证码", "验证码"),
    ];
    BLOCKED
        .iter()
        .find(|(needle, _)| {
            screen
                .words
                .iter()
                .any(|word| word.p >= MIN_TEXT_CONFIDENCE && word.t.contains(needle))
        })
        .map(|(_, reason)| *reason)
}

fn is_solo_frame(screen: &Screen) -> bool {
    matches!(
        observe_party(screen).status,
        PartyStatus::Solo | PartyStatus::CanCreateTeam
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MoveKind;

    fn screen(words: &[(&str, i32, i32)]) -> Screen {
        Screen {
            tag: "OTHER".into(),
            words: words
                .iter()
                .map(|(text, x, y)| Word {
                    t: (*text).into(),
                    x: *x,
                    y: *y,
                    p: 970,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_create_team_as_solo_capability() {
        let observed = observe_party(&screen(&[("创建队伍", 125, 559)]));
        assert_eq!(observed.status, PartyStatus::CanCreateTeam);
        assert!(observed.is_solo());
    }

    #[test]
    fn reads_team_list_without_mutating_it() {
        let observed = observe_party(&screen(&[("队伍列表", 450, 180)]));
        assert_eq!(observed.status, PartyStatus::TeamList);
    }

    #[test]
    fn exit_requires_two_identical_frames() {
        let mut task = PartyTask::new();
        let frame = screen(&[("退出队伍", 125, 559)]);
        assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Wait));
        let move_ = task.decide(&frame).unwrap();
        assert_eq!(move_.name, "退出队伍");
        assert!(matches!(move_.kind, MoveKind::Tap));
        assert!(task.exit_sent());
    }

    #[test]
    fn solo_receipt_finishes_after_two_reads() {
        let mut task = PartyTask::new();
        let frame = screen(&[("已退队", 400, 250)]);
        assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Wait));
        assert!(matches!(
            task.decide(&frame).unwrap().kind,
            MoveKind::Finish
        ));
    }

    #[test]
    fn create_and_exit_conflict_waits_without_clicking() {
        let mut task = PartyTask::new();
        let frame = screen(&[("创建队伍", 125, 559), ("退出队伍", 125, 559)]);
        let move_ = task.decide(&frame).unwrap();
        assert!(matches!(move_.kind, MoveKind::Wait));
    }

    #[test]
    fn destructive_party_words_fail_closed() {
        for word in [
            "解散队伍",
            "邀请入队",
            "踢出队伍",
            "队长转让",
            "交易",
            "支付",
        ] {
            let mut task = PartyTask::new();
            let move_ = task.decide(&screen(&[(word, 400, 300)])).unwrap();
            assert!(matches!(move_.kind, MoveKind::Fail), "{word}");
        }
    }

    #[test]
    fn weak_or_missing_evidence_waits() {
        let mut task = PartyTask::new();
        let move_ = task.decide(&screen(&[("队伍", 889, 110)])).unwrap();
        assert!(matches!(move_.kind, MoveKind::Wait));
    }
}
