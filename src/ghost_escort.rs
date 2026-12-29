//! Offline-safe state machines for the ghost and ordinary escort activities.
//!
//! These tasks intentionally operate on OCR words that are already visible in a
//! single game window.  They never synthesize a coordinate, send a shortcut, or
//! confirm a payment/deposit.  Ambiguous or risky screens return `Fail` so the
//! caller can hand the slot to a person.

use super::engine::{Move, Task};
use super::screen::{Screen, Word};

const MIN_TEXT_CONFIDENCE: i32 = 880;

fn exact<'a>(screen: &'a Screen, text: &str) -> Option<&'a Word> {
    screen
        .words
        .iter()
        .filter(|word| word.p >= MIN_TEXT_CONFIDENCE && word.t.trim() == text)
        .max_by_key(|word| word.p)
}

fn containing<'a>(screen: &'a Screen, text: &str) -> Option<&'a Word> {
    screen
        .words
        .iter()
        .filter(|word| word.p >= MIN_TEXT_CONFIDENCE && word.t.contains(text))
        .max_by_key(|word| word.p)
}

fn nearby<'a>(screen: &'a Screen, title: &Word, text: &str) -> Option<&'a Word> {
    screen
        .words
        .iter()
        .filter(|word| {
            word.p >= MIN_TEXT_CONFIDENCE
                && word.t.trim() == text
                && (word.y - title.y).abs() <= 35
                && (word.x - title.x).abs() <= 380
        })
        .min_by_key(|word| ((word.y - title.y).abs(), (word.x - title.x).abs()))
}

fn blocked_reason(screen: &Screen) -> Option<&'static str> {
    // These are deliberately narrower than `Screen::has("队伍")`: seeing a
    // normal party label is harmless, while changing party membership is not.
    const BLOCKED: &[(&str, &str)] = &[
        ("支付", "出现支付画面"),
        ("付款", "出现付款画面"),
        ("充值", "出现充值画面"),
        ("金币", "出现金币支付画面"),
        ("仙玉", "出现仙玉支付画面"),
        ("元宝", "出现元宝支付画面"),
        ("扣除", "出现扣除确认画面"),
        ("押金", "出现押金画面"),
        ("验证码", "出现验证码"),
        ("支付密码", "出现支付密码"),
        ("交易", "出现交易画面"),
        ("摆摊", "出现摆摊画面"),
        ("离队", "出现离队操作"),
        ("退出队伍", "出现退出队伍操作"),
        ("踢出队伍", "出现踢出队伍操作"),
        ("解散队伍", "出现解散队伍操作"),
        ("队伍解散", "出现队伍解散操作"),
        ("队长转让", "出现队长转让操作"),
        ("邀请入队", "出现邀请入队操作"),
    ];
    BLOCKED
        .iter()
        .find(|(needle, _)| screen.has(needle))
        .map(|(_, reason)| *reason)
}

fn parse_ghost_counter(word: &Word) -> Option<u8> {
    let text = word.t.replace('（', "(").replace('）', ")");
    if !(text.contains("捉鬼") || text.contains("抓鬼")) || !text.contains("/10") {
        return None;
    }
    let marker = text.find("/10")?;
    let prefix = &text[..marker];
    let digits = prefix
        .chars()
        .rev()
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>();
    if digits.is_empty() {
        return None;
    }
    digits
        .chars()
        .rev()
        .collect::<String>()
        .parse::<u8>()
        .ok()
        .filter(|number| (1..=10).contains(number))
}

fn ghost_counter<'a>(screen: &'a Screen) -> Option<(&'a Word, u8)> {
    screen
        .words
        .iter()
        .filter_map(|word| parse_ghost_counter(word).map(|number| (word, number)))
        .filter(|(word, _)| word.x >= 700 && word.x <= 900 && word.y >= 110 && word.y <= 520)
        .max_by_key(|(word, _)| word.p)
}

fn ghost_offer(screen: &Screen) -> bool {
    screen.has("是否继续捉鬼")
        || screen.has("是否继续抓鬼")
        || (screen.has("继续捉鬼") && screen.has("确定") && screen.has("取消"))
}

/// A bounded one-window ghost-hunting state machine.
///
/// `goal` is the number of ten-ghost rounds.  The default is one round, which
/// matches the conservative single-task entry point.  A caller may request a
/// larger number with [`GhostTask::with_goal`].
#[derive(Debug, Clone)]
pub struct GhostTask {
    goal: u32,
    finished: u32,
    joined: bool,
    claimed: bool,
    started: bool,
    current: u8,
    dialog_pending: bool,
    continue_pending: bool,
    stop_pending: bool,
}

impl Default for GhostTask {
    fn default() -> Self {
        Self::new()
    }
}

impl GhostTask {
    pub fn new() -> Self {
        Self::with_goal(1)
    }

    pub fn with_goal(goal: u32) -> Self {
        Self {
            goal: goal.max(1),
            finished: 0,
            joined: false,
            claimed: false,
            started: false,
            current: 0,
            dialog_pending: false,
            continue_pending: false,
            stop_pending: false,
        }
    }

    pub fn goal(&self) -> u32 {
        self.goal
    }

    pub fn finished_rounds(&self) -> u32 {
        self.finished
    }

    fn activity_entry(&mut self, screen: &Screen) -> Option<Move> {
        let title = ["捉鬼任务", "捉鬼", "抓鬼任务", "抓鬼"]
            .iter()
            .filter_map(|name| containing(screen, name))
            .max_by_key(|word| word.p);
        let Some(title) = title else { return None };
        if let Some(join) = nearby(screen, title, "参加") {
            self.joined = true;
            return Some(Move::tap("参加", join.x, join.y));
        }
        Some(Move::wait(400, "等待捉鬼任务行的参加按钮"))
    }

    fn after_round_dialog(&mut self, screen: &Screen) -> Option<Move> {
        if self.stop_pending {
            // The stop choice is only complete after the modal disappears.  A
            // fresh frame without the offer is the minimum offline evidence.
            if !ghost_offer(screen) {
                self.finished = self.finished.saturating_add(1);
                self.dialog_pending = false;
                self.stop_pending = false;
                return Some(Move::finish(format!("捉鬼已完成 {} 轮", self.finished)));
            }
            return Some(Move::wait(450, "等待捉鬼结束弹窗关闭"));
        }
        if self.continue_pending {
            if let Some((_, number)) = ghost_counter(screen) {
                if number == 1 && !ghost_offer(screen) {
                    self.finished = self.finished.saturating_add(1);
                    self.current = 0;
                    self.started = false;
                    self.dialog_pending = false;
                    self.continue_pending = false;
                    return None;
                }
            }
            return Some(Move::wait(450, "等待捉鬼续轮进度刷新"));
        }
        None
    }
}

impl Task for GhostTask {
    fn name(&self) -> &str {
        "捉鬼任务"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = blocked_reason(screen) {
            return Some(Move::fail(format!(
                "捉鬼安全门：{reason}，停止等待人工核实"
            )));
        }
        if self.finished >= self.goal && !self.dialog_pending {
            return Some(Move::finish(format!("捉鬼已完成 {} 轮", self.finished)));
        }

        if self.dialog_pending {
            if let Some(action) = self.after_round_dialog(screen) {
                return Some(action);
            }
        }

        if ghost_offer(screen) {
            if self.dialog_pending {
                return Some(Move::wait(450, "捉鬼弹窗已响应，等待关闭"));
            }
            if !self.started && self.current != 10 {
                return Some(Move::wait(450, "未核实捉鬼本轮进度，暂不响应弹窗"));
            }
            let button_text = if self.finished.saturating_add(1) >= self.goal {
                "取消"
            } else {
                "确定"
            };
            let Some(button) = exact(screen, button_text) else {
                return Some(Move::wait(450, "等待捉鬼弹窗按钮清晰"));
            };
            self.dialog_pending = true;
            self.continue_pending = button_text == "确定";
            self.stop_pending = button_text == "取消";
            return Some(Move::tap(
                if self.continue_pending {
                    "继续捉鬼"
                } else {
                    "停捉鬼"
                },
                button.x,
                button.y,
            ));
        }

        if screen.tag == "LIST" {
            if let Some(action) = self.activity_entry(screen) {
                return Some(action);
            }
            return Some(Move::wait(400, "等待捉鬼任务列表"));
        }

        if !self.claimed {
            if let Some(button) = ["领捉鬼", "领捉鬼", "接取捉鬼"]
                .iter()
                .find_map(|name| exact(screen, name))
            {
                self.claimed = true;
                return Some(Move::tap("领捉鬼", button.x, button.y));
            }
        }

        if screen.tag == "FIGHT" || screen.has("战斗中") || screen.has("自动战斗") {
            return Some(Move::wait(700, "捉鬼战斗中，等待本轮进度"));
        }

        if let Some((counter, number)) = ghost_counter(screen) {
            if self.dialog_pending {
                return Some(Move::wait(450, "等待捉鬼弹窗状态稳定"));
            }
            if number < self.current {
                return Some(Move::wait(450, "捉鬼进度回退，等待稳定画面"));
            }
            self.current = number;
            if number == 10 {
                self.started = true;
                return Some(Move::wait(650, "本轮十只捉鬼已达成，等待续轮弹窗"));
            }
            if !self.started {
                self.started = true;
                return Some(Move::tap("点捉鬼", counter.x, counter.y));
            }
            return Some(Move::wait(
                700,
                format!("自动捉鬼中 · 当前第 {number}/10 只"),
            ));
        }

        if self.claimed || self.joined {
            return Some(Move::wait(500, "等待捉鬼任务栏或战斗画面"));
        }
        if screen.tag == "MAP" {
            if let Some(activity) =
                screen.find("活动", Some(280), Some(51), 28, 22, MIN_TEXT_CONFIDENCE)
            {
                return Some(Move::tap("活动", activity.x, activity.y));
            }
        }
        Some(Move::wait(500, "等待捉鬼活动入口"))
    }
}

/// Ordinary escort task with a strict safety gate.
///
/// The ordinary option may be selected when both visible escort options are
/// present.  The deposit dialog is deliberately a hard stop.  This keeps the
/// task within the requested no-payment boundary and never confirms a deposit.
#[derive(Debug, Clone)]
pub struct EscortTask {
    goal: u32,
    finished: u32,
    joined: bool,
    selected: bool,
}

impl Default for EscortTask {
    fn default() -> Self {
        Self::new()
    }
}

impl EscortTask {
    pub fn new() -> Self {
        Self::with_goal(3)
    }

    pub fn with_goal(goal: u32) -> Self {
        Self {
            goal: goal.max(1),
            finished: 0,
            joined: false,
            selected: false,
        }
    }

    pub fn finished_trips(&self) -> u32 {
        self.finished
    }

    fn escort_title<'a>(&self, screen: &'a Screen) -> Option<&'a Word> {
        ["运镖任务", "运镖", "押镖"]
            .iter()
            .filter_map(|name| containing(screen, name))
            .max_by_key(|word| word.p)
    }

    fn list_count(&self, screen: &Screen) -> Option<u32> {
        let title = self.escort_title(screen)?;
        screen.words.iter().find_map(|word| {
            let text = word.t.replace('：', ":");
            let rest = text.strip_prefix("次数")?;
            let value = rest.strip_suffix("/3")?.parse::<u32>().ok()?;
            if value <= 3
                && word.p >= MIN_TEXT_CONFIDENCE
                && (word.y - title.y).abs() <= 70
                && (word.x - title.x).abs() <= 260
            {
                Some(value)
            } else {
                None
            }
        })
    }

    fn ordinary_menu(screen: &Screen) -> Option<&Word> {
        // A normal menu commonly shows the difficult option beside the normal
        // one.  The latter is the only button this task is allowed to tap.
        let normal = ["押送普通镖银", "普通镖银"]
            .iter()
            .find_map(|name| exact(screen, name));
        if let Some(normal) = normal {
            if screen.has("押送高级镖银") || screen.has("高级镖银") {
                return Some(normal);
            }
            return Some(normal);
        }
        None
    }

    fn high_level_selected(screen: &Screen) -> bool {
        let has_high = screen.has("押送高级镖银") || screen.has("高级镖银");
        let has_normal = screen.has("押送普通镖银") || screen.has("普通镖银");
        has_high && !has_normal
    }
}

impl Task for EscortTask {
    fn name(&self) -> &str {
        "普通镖任务"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = blocked_reason(screen) {
            return Some(Move::fail(format!(
                "普通镖安全门：{reason}，停止等待人工核实"
            )));
        }
        if screen.has("押金") || screen.has("交付押金") {
            return Some(Move::fail(
                "普通镖出现押金确认，未点击确定，停止等待人工核实",
            ));
        }
        if Self::high_level_selected(screen) {
            return Some(Move::fail("检测到高级镖选项，停止等待人工核实"));
        }
        if self.finished >= self.goal {
            return Some(Move::finish(format!("普通镖已完成 {} 趟", self.finished)));
        }

        if screen.tag == "LIST" {
            if let Some(count) = self.list_count(screen) {
                if count >= self.goal {
                    self.finished = count;
                    return Some(Move::finish(format!("普通镖活动次数 {count}/3，已完成")));
                }
                if count > self.finished {
                    self.finished = count;
                }
            }
            if let Some(title) = self.escort_title(screen) {
                if let Some(join) = nearby(screen, title, "参加") {
                    self.joined = true;
                    return Some(Move::tap("参加", join.x, join.y));
                }
                return Some(Move::wait(400, "等待普通镖活动行的参加按钮"));
            }
            return Some(Move::wait(400, "等待运镖活动列表"));
        }

        if let Some(button) = Self::ordinary_menu(screen) {
            if self.selected {
                return Some(Move::wait(500, "普通镖选项已点击，等待后续画面"));
            }
            self.selected = true;
            return Some(Move::tap("选普通镖", button.x, button.y));
        }

        if screen.has("运镖中")
            || screen.has("距离运镖完成")
            || screen.has("自动寻路")
            || screen.tag == "FIGHT"
        {
            return Some(Move::wait(700, "普通镖运输或战斗中，等待返回"));
        }

        if self.joined || self.selected {
            return Some(Move::wait(500, "等待普通镖菜单或运镖进度"));
        }
        if screen.tag == "MAP" {
            if let Some(activity) =
                screen.find("活动", Some(280), Some(51), 28, 22, MIN_TEXT_CONFIDENCE)
            {
                return Some(Move::tap("活动", activity.x, activity.y));
            }
        }
        Some(Move::wait(500, "等待普通镖活动入口"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tag: &str, words: &[(&str, i32, i32)]) -> Screen {
        Screen {
            tag: tag.into(),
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
    fn ghost_round_starts_and_stops_after_offer() {
        let mut task = GhostTask::new();
        let list = frame("LIST", &[("捉鬼任务", 320, 220), ("参加", 650, 220)]);
        assert_eq!(task.decide(&list).unwrap().name, "参加");
        let claim = frame("MASTER", &[("领捉鬼", 540, 400)]);
        assert_eq!(task.decide(&claim).unwrap().name, "领捉鬼");
        let first = frame("MAP", &[("捉鬼(1/10)", 772, 154)]);
        assert_eq!(task.decide(&first).unwrap().name, "点捉鬼");
        let tenth = frame("MAP", &[("捉鬼(10/10)", 772, 154)]);
        assert!(matches!(
            task.decide(&tenth).unwrap().kind,
            super::super::engine::MoveKind::Wait
        ));
        let offer = frame(
            "OTHER",
            &[
                ("已捉完10只鬼，是否继续捉鬼?", 450, 320),
                ("确定", 543, 391),
                ("取消", 373, 391),
            ],
        );
        assert_eq!(task.decide(&offer).unwrap().name, "停捉鬼");
        assert!(matches!(
            task.decide(&frame("MAP", &[])).unwrap().kind,
            super::super::engine::MoveKind::Finish
        ));
        assert_eq!(task.finished_rounds(), 1);
    }

    #[test]
    fn escort_selects_only_ordinary_menu_and_stops_at_deposit() {
        let mut task = EscortTask::with_goal(1);
        let list = frame(
            "LIST",
            &[
                ("运镖任务", 320, 220),
                ("次数0/3", 320, 266),
                ("参加", 650, 220),
            ],
        );
        assert_eq!(task.decide(&list).unwrap().name, "参加");
        let menu = frame(
            "MAP",
            &[
                ("请选择要做的事", 710, 368),
                ("押送普通镖银", 761, 433),
                ("押送高级镖银(有难度)", 761, 485),
            ],
        );
        assert_eq!(task.decide(&menu).unwrap().name, "选普通镖");
        let deposit = frame(
            "OTHER",
            &[
                ("交付押金30000，押送1趟普通镖银?", 453, 323),
                ("取消", 373, 391),
                ("确定", 543, 391),
            ],
        );
        assert!(matches!(
            task.decide(&deposit).unwrap().kind,
            super::super::engine::MoveKind::Fail
        ));
    }

    #[test]
    fn escort_risks_fail_closed() {
        for text in ["支付", "验证码", "退出队伍"] {
            let mut task = EscortTask::new();
            assert!(matches!(
                task.decide(&frame("OTHER", &[(text, 400, 300)]))
                    .unwrap()
                    .kind,
                super::super::engine::MoveKind::Fail
            ));
        }
        let mut task = EscortTask::new();
        assert!(matches!(
            task.decide(&frame("MAP", &[("押送高级镖银(有难度)", 761, 485)]))
                .unwrap()
                .kind,
            super::super::engine::MoveKind::Fail
        ));
    }
}
