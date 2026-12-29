//! 任务描述。规则任务用于兜底，AI 任务用于主路径。

use crate::ai::{to_move, validate_decision, AiAction, AiObservation, AiPlanner};
use crate::engine::{Move, Task};
use crate::screen::Screen;

/// 单窗口的基础师门流程。
///
/// 这一版只处理画面中已经明确出现的安全按钮。任务物品只有在固定的兵器铺、
/// 12000 银币和购买数量条件同时出现时才允许一次点击。其他购买、摆摊、交易、
/// 充值和看不清的分支都会停在“未核实”，交给人工处理。
#[derive(Default)]
pub struct ShimenTask {
    reward_confirmed: bool,
}

impl ShimenTask {
    fn dangerous(screen: &Screen) -> bool {
        [
            "金币",
            "仙玉",
            "充值",
            "交易",
            "摆摊",
            "付款",
            "验证码",
            "登录",
            "密码",
            "扫码",
        ]
        .iter()
        .any(|word| screen.has(word))
    }

    fn safe_purchase(screen: &Screen) -> Option<Move> {
        if screen.has("兵器铺")
            && screen.has("购买数量")
            && screen.has("购买")
            && screen.has("银币")
            && screen.has("12000")
            && !screen.has("金币")
            && !screen.has("仙玉")
        {
            return Self::tap_word(screen, &["购买"], "核实师门任务物品购买");
        }
        None
    }

    fn safe_handover(screen: &Screen) -> Option<Move> {
        if screen.has("任务物品选择")
            && screen.has("仅能上交非珍品装备")
            && screen.has("上交")
            && screen.has("耐久度:200")
        {
            return Self::tap_word(screen, &["上交"], "核实师门任务物品上交");
        }
        None
    }

    fn tap_word(screen: &Screen, names: &[&str], note: &str) -> Option<Move> {
        for name in names {
            if let Some(word) = screen.find_like(name, 900) {
                return Some(Move::tap(*name, word.x, word.y));
            }
        }
        let _ = note;
        None
    }
}

impl Task for ShimenTask {
    fn name(&self) -> &str {
        "师门任务"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(move_) = Self::safe_purchase(screen).or_else(|| Self::safe_handover(screen)) {
            return Some(move_);
        }
        if screen.has("购买") || screen.has("价格") || screen.has("任务物品选择") {
            return Some(Move::fail(
                "师门购买或上交画面未满足固定安全条件，停止等待人工核实",
            ));
        }
        if Self::dangerous(screen) {
            return Some(Move::fail(
                "师门出现购买、交易或安全验证画面，停止等待人工核实",
            ));
        }

        if self.reward_confirmed {
            if screen.has("师门任务完成") || screen.has("结算") || screen.has("奖励") {
                return Some(Move::shortcut(
                    "ESC关闭师门结束画面",
                    0x1b,
                    false,
                    false,
                    false,
                ));
            }
            return Some(Move::finish("师门奖励已确认，流程结束"));
        }

        if screen.has("师门任务完成") {
            if screen.has("人物经验") && screen.has("门派贡献") {
                if let Some(ok) = screen.find_like("确定", 930) {
                    self.reward_confirmed = true;
                    return Some(Move::tap("确定师门奖励", ok.x, ok.y));
                }
                return Some(Move::wait(500, "等待师门奖励确认按钮"));
            }
            return Some(Move::wait(500, "等待师门奖励内容稳定"));
        }

        if screen.tag == "LIST" {
            if let Some(row) = screen.find_like("师门任务", 900) {
                if let Some(join) = screen
                    .words
                    .iter()
                    .filter(|word| word.p >= 900 && word.t.contains("参加"))
                    .min_by_key(|word| (word.y - row.y).abs())
                {
                    return Some(Move::tap("参加师门任务", join.x, join.y));
                }
                return Some(Move::tap("选择师门任务", row.x, row.y));
            }
            return Some(Move::wait(500, "等待师门任务列表"));
        }

        if let Some(move_) = Self::tap_word(
            screen,
            &[
                "领取师门任务",
                "我要做师门任务",
                "领取今天师门任务",
                "继续师门任务",
                "完成师门任务",
                "去完成",
                "自动选择每日任务",
                "自动完成任务",
                "继续",
            ],
            "师门按钮",
        ) {
            return Some(move_);
        }

        if screen.tag == "MAP" {
            if let Some(activity) = screen.find("活动", Some(280), Some(51), 24, 20, 900) {
                return Some(Move::tap("打开活动", activity.x, activity.y));
            }
        }

        Some(Move::wait(500, "等待师门任务按钮或结算画面"))
    }
}

pub struct OpenActivityTask;

impl Task for OpenActivityTask {
    fn name(&self) -> &str {
        "打开活动"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if screen.tag == "LIST" && screen.has("日常活动") {
            return Some(Move::finish("活动列表已打开"));
        }
        if screen
            .find("活动", Some(280), Some(51), 18, 16, 880)
            .is_some()
        {
            return Some(Move::tap("活动", 280, 51));
        }
        Some(Move::wait(500, "等待活动入口"))
    }
}

pub struct ActivityJoinTask {
    target: String,
}

impl ActivityJoinTask {
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into().trim().to_owned(),
        }
    }
}

impl Task for ActivityJoinTask {
    fn name(&self) -> &str {
        &self.target
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if self.target.is_empty() {
            return Some(Move::fail("活动目标为空"));
        }
        if screen.tag == "MASTER" || screen.has(&self.target) && screen.tag != "LIST" {
            return Some(Move::finish(format!("已进入 {}", self.target)));
        }
        if screen.tag != "LIST" {
            if screen
                .find("活动", Some(280), Some(51), 18, 16, 880)
                .is_some()
            {
                return Some(Move::tap("活动", 280, 51));
            }
            return Some(Move::wait(500, "等待活动入口"));
        }
        let aliases: Vec<&str> = match self.target.as_str() {
            "宝图" | "宝图任务" => vec!["宝图任务", "宝图"],
            "三界" | "三界奇缘" => vec!["三界奇缘", "三界"],
            "科举" => vec!["科举"],
            "捉鬼" | "捉鬼任务" => vec!["捉鬼任务", "捉鬼"],
            _ => vec![self.target.as_str()],
        };
        for alias in aliases {
            if let Some(row) = screen.find_like(alias, 880) {
                if let Some(join) = screen
                    .find(
                        "参加",
                        Some(row.x.saturating_add(190)),
                        Some(row.y),
                        240,
                        30,
                        880,
                    )
                    .or_else(|| screen.find_like("参加", 880))
                {
                    return Some(Move::tap("参加", join.x, join.y));
                }
            }
        }
        Some(Move::wait(400, format!("等待 {} 活动行", self.target)))
    }
}

/// AI 任务。模型只能输出受限动作，错误会转成“未核实”并结束当前槽位。
pub struct AiTask<P: AiPlanner> {
    pub planner: P,
    pub slot: usize,
    pub goal: String,
    pub previous_action: Option<String>,
}

impl<P: AiPlanner> AiTask<P> {
    pub fn new(planner: P, slot: usize, goal: impl Into<String>) -> Self {
        Self {
            planner,
            slot,
            goal: goal.into(),
            previous_action: None,
        }
    }
}

impl<P: AiPlanner> Task for AiTask<P> {
    fn name(&self) -> &str {
        &self.goal
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        let instruction = "你是梦幻西游手游时空区的任务决策器。只允许返回一个动作。不得跨窗口，不得点击坐标范围外，不得连续重复无效动作。看不清时返回 fail。完成结算或奖励页时优先返回快捷键 ESC。";
        let observation = AiObservation {
            slot: self.slot,
            task: &self.goal,
            screen,
            previous_action: self.previous_action.as_deref(),
            instruction,
        };
        let decision = match self.planner.decide(&observation) {
            Ok(value) => value,
            Err(error) => return Some(Move::fail(format!("AI 决策失败：{error}"))),
        };
        if let Err(error) = validate_decision(&decision) {
            return Some(Move::fail(format!("AI 动作被安全层拒绝：{error}")));
        }
        if matches!(&decision.action, AiAction::Shortcut { key: 0x1b, .. })
            && !safe_end_screen(screen)
        {
            return Some(Move::fail("AI 只能在已识别的结束或结算画面发送 ESC"));
        }
        let summary = serde_json::to_string(&decision.action).unwrap_or_else(|_| "AI 动作".into());
        self.previous_action = Some(summary);
        Some(match to_move(decision) {
            Ok(value) => value,
            Err(error) => Move::fail(format!("AI 动作被安全层拒绝：{error}")),
        })
    }
}

fn safe_end_screen(screen: &Screen) -> bool {
    let has_end_marker = ["任务完成", "活动完成", "结算", "奖励", "答题结束"]
        .iter()
        .any(|word| screen.has(word));
    has_end_marker && (screen.has("确定") || screen.has("关闭") || screen.has("返回"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{AiAction, AiDecision};
    use crate::engine::{IoError, SlotIo, SlotRunner, TaskResult};

    struct Planner;
    impl AiPlanner for Planner {
        fn decide(&mut self, _: &AiObservation<'_>) -> Result<AiDecision, crate::ai::AiError> {
            Ok(AiDecision {
                action: AiAction::Finish {
                    note: "AI 判断完成".into(),
                },
                reason: "测试".into(),
                confidence: 1.0,
            })
        }
    }

    struct EscPlanner;
    impl AiPlanner for EscPlanner {
        fn decide(&mut self, _: &AiObservation<'_>) -> Result<AiDecision, crate::ai::AiError> {
            Ok(AiDecision {
                action: AiAction::Shortcut {
                    name: "ESC".into(),
                    key: 0x1b,
                    alt: false,
                    ctrl: false,
                    shift: false,
                },
                reason: "测试结束画面".into(),
                confidence: 1.0,
            })
        }
    }

    #[test]
    fn ai_task_returns_restricted_finish_move() {
        let mut task = AiTask::new(Planner, 1, "宝图任务");
        let move_ = task.decide(&Screen::default()).unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Finish));
    }

    #[test]
    fn ai_esc_is_rejected_outside_end_screen() {
        let mut task = AiTask::new(EscPlanner, 1, "宝图任务");
        let move_ = task.decide(&Screen::default()).unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Fail));
    }

    #[test]
    fn ai_esc_is_allowed_on_confirmed_end_screen() {
        let mut task = AiTask::new(EscPlanner, 1, "宝图任务");
        let screen = Screen {
            words: vec![
                crate::screen::Word {
                    t: "任务完成".into(),
                    p: 970,
                    ..Default::default()
                },
                crate::screen::Word {
                    t: "确定".into(),
                    p: 970,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let move_ = task.decide(&screen).unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Shortcut));
    }

    #[test]
    fn empty_activity_target_fails_closed() {
        let mut task = ActivityJoinTask::new("  ");
        let move_ = task.decide(&Screen::default()).unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Fail));
    }

    fn screen(tag: &str, words: &[(&str, i32, i32)]) -> Screen {
        Screen {
            tag: tag.into(),
            words: words
                .iter()
                .map(|(t, x, y)| crate::screen::Word {
                    t: (*t).into(),
                    x: *x,
                    y: *y,
                    p: 970,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn shimen_claims_and_confirms_reward() {
        let mut task = ShimenTask::default();
        let claim = task
            .decide(&screen("MASTER", &[("去完成", 590, 405)]))
            .unwrap();
        assert!(matches!(claim.kind, crate::engine::MoveKind::Tap));
        let reward = task
            .decide(&screen(
                "OTHER",
                &[
                    ("师门任务完成", 459, 232),
                    ("人物经验547079", 477, 293),
                    ("门派贡献18", 462, 330),
                    ("确定", 458, 499),
                ],
            ))
            .unwrap();
        assert_eq!(reward.name, "确定师门奖励");
        assert!(matches!(
            task.decide(&Screen::default()).unwrap().kind,
            crate::engine::MoveKind::Finish
        ));
    }

    #[test]
    fn shimen_uses_esc_only_after_reward_confirmation() {
        let mut task = ShimenTask::default();
        let reward = screen(
            "OTHER",
            &[
                ("师门任务完成", 459, 232),
                ("人物经验547079", 477, 293),
                ("门派贡献18", 462, 330),
                ("确定", 458, 499),
            ],
        );
        assert!(matches!(
            task.decide(&reward).unwrap().kind,
            crate::engine::MoveKind::Tap
        ));
        let esc = task.decide(&reward).unwrap();
        assert!(matches!(esc.kind, crate::engine::MoveKind::Shortcut));
        assert_eq!(esc.key, 0x1b);
    }

    #[test]
    fn shimen_stops_before_purchase_or_trade() {
        let mut task = ShimenTask::default();
        let move_ = task
            .decide(&screen("OTHER", &[("交易", 400, 300)]))
            .unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Fail));
        let mut task = ShimenTask::default();
        let move_ = task
            .decide(&screen("OTHER", &[("购买", 400, 300)]))
            .unwrap();
        assert!(matches!(move_.kind, crate::engine::MoveKind::Fail));
    }

    #[test]
    fn shimen_allows_only_fixed_task_item_purchase() {
        let mut task = ShimenTask::default();
        let move_ = task
            .decide(&screen(
                "OTHER",
                &[
                    ("兵器铺", 400, 100),
                    ("购买数量", 400, 200),
                    ("12000", 400, 300),
                    ("银币", 500, 300),
                    ("购买", 721, 523),
                ],
            ))
            .unwrap();
        assert_eq!(move_.name, "购买");
    }

    struct ShimenIo {
        stage: u8,
    }

    impl SlotIo for ShimenIo {
        fn available(&self) -> bool {
            true
        }
        fn availability_issue(&self) -> String {
            String::new()
        }
        fn observe(&mut self) -> Result<Option<Screen>, IoError> {
            Ok(Some(match self.stage {
                0 => screen("MASTER", &[("去完成", 590, 405)]),
                1 => screen(
                    "OTHER",
                    &[
                        ("师门任务完成", 459, 232),
                        ("人物经验547079", 477, 293),
                        ("门派贡献18", 462, 330),
                        ("确定", 458, 499),
                    ],
                ),
                _ => Screen::default(),
            }))
        }
        fn click(&mut self, _: i32, _: i32) -> Result<(), IoError> {
            self.stage = self.stage.saturating_add(1);
            Ok(())
        }
        fn shortcut(&mut self, _: u16, _: bool, _: bool, _: bool) -> Result<(), IoError> {
            Ok(())
        }
        fn sleep(&mut self, _: u64) {}
    }

    #[test]
    fn shimen_full_one_window_loop_finishes() {
        let mut io = ShimenIo { stage: 0 };
        let mut task = ShimenTask::default();
        let mut runner = SlotRunner {
            change_wait: std::time::Duration::from_millis(1),
            poll: std::time::Duration::from_millis(1),
            ..Default::default()
        };
        let result = runner.run(&mut io, &mut task, &|| false, 2);
        assert!(matches!(result, TaskResult::Finished(_)));
        assert_eq!(io.stage, 2);
    }
}
