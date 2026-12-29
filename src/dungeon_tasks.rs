//! OCR-only state machines for one-window tower and ordinary dungeon runs.
//!
//! The implementation deliberately has a small action surface.  It may tap a
//! high-confidence, exact OCR button for entering, continuing, starting,
//! advancing, or enabling an automatic challenge.  Combat, loading, story
//! panels, and all uncertain screens are left to the next observation.  A
//! settlement is terminal only after an explicit success/completion marker is
//! visible together with settlement evidence.

use crate::engine::{Move, Task};
use crate::screen::{Screen, Word};

const MIN_BUTTON_CONFIDENCE: i32 = 930;
const MIN_TEXT_CONFIDENCE: i32 = 880;

/// The two low-risk dungeon surfaces supported by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DungeonTaskKind {
    /// 秘境降妖 / tower run.
    Tower,
    /// A normal, non-侠士 dungeon.
    Ordinary,
}

impl DungeonTaskKind {
    /// Compatibility aliases for callers that use the longer names.
    #[allow(non_upper_case_globals)]
    pub const SecretTower: Self = Self::Tower;
    #[allow(non_upper_case_globals)]
    pub const OrdinaryDungeon: Self = Self::Ordinary;

    pub fn label(self) -> &'static str {
        match self {
            Self::Tower => "秘境降妖",
            Self::Ordinary => "普通副本",
        }
    }
}

impl std::str::FromStr for DungeonTaskKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim() {
            "秘境降妖" | "秘境" | "秘境入场" => Ok(Self::Tower),
            "普通副本" | "副本" => Ok(Self::Ordinary),
            other => Err(format!("不支持的副本任务：{other}")),
        }
    }
}

/// A bounded state machine for one game window.
#[derive(Debug, Clone)]
pub struct DungeonTask {
    kind: DungeonTaskKind,
    entered: bool,
    stage: Option<u32>,
    last_action_fingerprint: Option<String>,
    last_action: Option<String>,
}

/// A descriptive alias for code that schedules tower runs separately.
pub type TowerTask = DungeonTask;

impl DungeonTask {
    pub fn new(kind: DungeonTaskKind) -> Self {
        Self {
            kind,
            entered: false,
            stage: None,
            last_action_fingerprint: None,
            last_action: None,
        }
    }

    pub fn tower() -> Self {
        Self::new(DungeonTaskKind::Tower)
    }

    pub fn ordinary() -> Self {
        Self::new(DungeonTaskKind::Ordinary)
    }

    pub fn kind(&self) -> DungeonTaskKind {
        self.kind
    }

    pub fn entered(&self) -> bool {
        self.entered
    }

    pub fn stage(&self) -> Option<u32> {
        self.stage
    }

    fn wait(&self, note: impl Into<String>) -> Option<Move> {
        Some(Move::wait(450, note))
    }

    fn fail(&self, note: impl Into<String>) -> Option<Move> {
        Some(Move::fail(note))
    }

    fn recognized_surface(&self, screen: &Screen) -> bool {
        match self.kind {
            DungeonTaskKind::Tower => exact_any(screen, &["秘境降妖", "秘境", "秘境入场"]),
            DungeonTaskKind::Ordinary => {
                exact_any(screen, &["普通副本", "副本", "副本任务", "进入副本"])
                    && !screen.has("秘境降妖")
            }
        }
    }

    fn button_is_new(&self, screen: &Screen, button: &Word) -> bool {
        let fingerprint = screen.fingerprint();
        self.last_action_fingerprint.as_deref() != Some(fingerprint.as_str())
            || self.last_action.as_deref() != Some(button.t.trim())
    }

    fn candidate_buttons<'a>(&self, screen: &'a Screen) -> Vec<&'a Word> {
        // Keep this list exact.  In particular, a generic "确定", "挑战", or
        // "进入" is never enough evidence for an automated click.
        const SAFE: &[&str] = &[
            "进入秘境",
            "进入副本",
            "确认入场",
            "开始挑战",
            "继续挑战",
            "下一关",
            "进入战斗",
            "自动挑战",
        ];
        screen
            .words
            .iter()
            .filter(|word| {
                word.p >= MIN_BUTTON_CONFIDENCE && SAFE.iter().any(|label| word.t.trim() == *label)
            })
            .collect()
    }

    fn choose_button<'a>(&self, screen: &'a Screen) -> Result<Option<&'a Word>, &'static str> {
        let buttons = self.candidate_buttons(screen);
        if buttons.is_empty() {
            return Ok(None);
        }

        // A duplicated OCR box is harmless only when it is at the same point.
        // Distinct labels or distinct coordinates need a human decision.
        let mut unique = Vec::<(&str, i32, i32)>::new();
        for button in buttons {
            let key = (button.t.trim(), button.x, button.y);
            if !unique.contains(&key) {
                unique.push(key);
            }
        }
        if unique.len() != 1 {
            return Err("检测到多个进入或挑战按钮，无法确认唯一动作");
        }
        Ok(self.candidate_buttons(screen).into_iter().find(|button| {
            button.t.trim() == unique[0].0 && button.x == unique[0].1 && button.y == unique[0].2
        }))
    }

    fn record_button(&mut self, screen: &Screen, button: &Word) -> Move {
        self.entered = true;
        self.last_action_fingerprint = Some(screen.fingerprint());
        self.last_action = Some(button.t.trim().to_string());
        Move::tap(button.t.trim(), button.x, button.y)
    }
}

impl Default for DungeonTask {
    fn default() -> Self {
        Self::tower()
    }
}

impl Task for DungeonTask {
    fn name(&self) -> &str {
        self.kind.label()
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = blocked_screen(screen) {
            return self.fail(reason);
        }
        if let Some(reason) = count_conflict(screen) {
            return self.fail(reason);
        }
        if screen.has("挑战失败") || screen.has("战斗失败") || screen.has("秘境失败") {
            return self.fail("副本失败结果已确认，停止继续点击");
        }

        // A combat or loading frame is deliberately passive.  OCR buttons in
        // the fight UI are not treated as dungeon progression controls.
        if screen.tag == "FIGHT" || loading_screen(screen) {
            return self.wait("战斗或加载中，等待下一帧");
        }

        if settlement_confirmed(screen) {
            if self.entered || self.recognized_surface(screen) {
                return Some(Move::finish(format!("{}完成结算已确认", self.kind.label())));
            }
            return self.wait("看到结算文字，但尚未核实本轮副本入口");
        }

        if screen.has("请选择技能")
            || screen.has("选择技能")
            || screen.has("技能选择")
            || (screen.has("技能") && (screen.has("选择") || screen.has("请选择")))
        {
            return self.fail("技能选择不清，停止副本操作");
        }

        if self.kind == DungeonTaskKind::Tower && screen.has("副本") && !screen.has("秘境") {
            return self.fail("当前画面与秘境降妖类型冲突");
        }
        if self.kind == DungeonTaskKind::Ordinary && screen.has("秘境降妖") {
            return self.fail("当前画面与普通副本类型冲突");
        }

        let stage = match read_stage(screen) {
            Ok(stage) => stage,
            Err(reason) => return self.fail(reason),
        };
        if let Some(stage) = stage {
            if let Some(previous) = self.stage {
                if stage < previous {
                    return self.fail("关卡倒退或画面冲突，停止继续挑战");
                }
            }
            self.stage = Some(stage);
        }

        let surface = self.recognized_surface(screen);
        if !self.entered && !surface {
            return self.wait(format!("等待{}入口 OCR", self.kind.label()));
        }

        let button = match self.choose_button(screen) {
            Ok(button) => button,
            Err(reason) => return self.fail(reason),
        };
        let Some(button) = button else {
            return self.wait(if self.entered {
                "已进入副本，等待下一关、挑战按钮或明确结算"
            } else {
                "等待明确的进入或开始挑战按钮"
            });
        };
        if !self.button_is_new(screen, button) {
            return self.wait("按钮画面未变化，等待动作结果");
        }
        Some(self.record_button(screen, button))
    }
}

fn loading_screen(screen: &Screen) -> bool {
    ["加载", "读取中", "请稍候", "战斗中", "进入战斗中"]
        .iter()
        .any(|text| screen.has(text))
}

fn exact_any(screen: &Screen, labels: &[&str]) -> bool {
    screen.words.iter().any(|word| {
        word.p >= MIN_TEXT_CONFIDENCE && labels.iter().any(|label| word.t.trim() == *label)
    })
}

fn blocked_screen(screen: &Screen) -> Option<&'static str> {
    const BLOCKED: &[(&str, &str)] = &[
        ("高级", "检测到高级或高难度副本，停止操作"),
        ("侠士", "检测到侠士副本，停止操作"),
        ("精英", "检测到精英副本，停止操作"),
        ("困难", "检测到困难副本，停止操作"),
        ("支付", "检测到支付画面，停止操作"),
        ("付款", "检测到付款画面，停止操作"),
        ("充值", "检测到充值画面，停止操作"),
        ("付费", "检测到付费提示，停止操作"),
        ("仙玉", "检测到仙玉消耗，停止操作"),
        ("金币", "检测到金币消耗，停止操作"),
        ("银币", "检测到银币消耗，停止操作"),
        ("消耗", "检测到资源消耗，停止操作"),
        ("扣除", "检测到扣除确认，停止操作"),
        ("花费", "检测到花费提示，停止操作"),
        ("购买", "检测到购买提示，停止操作"),
        ("押金", "检测到押金提示，停止操作"),
        ("次数不足", "检测到挑战次数不足，停止操作"),
        ("次数已用完", "检测到挑战次数已用完，停止操作"),
        ("今日已完成", "检测到今日任务已完成，停止操作"),
        ("重新挑战", "检测到重新挑战提示，停止操作"),
        ("重置", "检测到重置操作，停止操作"),
        ("扫荡", "检测到扫荡操作，停止操作"),
        ("复活", "检测到复活操作，停止操作"),
        ("退出队伍", "检测到退出队伍操作，停止操作"),
        ("离队", "检测到离队操作，停止操作"),
        ("解散队伍", "检测到解散队伍操作，停止操作"),
        ("踢出队伍", "检测到踢出队伍操作，停止操作"),
        ("队长转让", "检测到队长转让操作，停止操作"),
        ("邀请入队", "检测到邀请入队操作，停止操作"),
        ("验证码", "检测到验证码，停止操作"),
        ("密码", "检测到密码输入，停止操作"),
        ("登录", "检测到登录提示，停止操作"),
        ("验证", "检测到验证提示，停止操作"),
    ];
    BLOCKED
        .iter()
        .find(|(needle, _)| screen.has(needle))
        .map(|(_, reason)| *reason)
}

fn count_conflict(screen: &Screen) -> Option<&'static str> {
    let mut seen: Option<Vec<u32>> = None;
    for word in screen
        .words
        .iter()
        .filter(|word| word.p >= MIN_TEXT_CONFIDENCE && word.t.contains("次数"))
    {
        let values = digit_runs(&word.t);
        if values.is_empty() {
            continue;
        }
        if values.first() == Some(&0) {
            return Some("挑战次数为零，停止继续点击");
        }
        if let Some(previous) = &seen {
            if previous != &values {
                return Some("挑战次数 OCR 互相冲突，停止操作");
            }
        } else {
            seen = Some(values);
        }
    }
    None
}

fn digit_runs(value: &str) -> Vec<u32> {
    let mut result = Vec::new();
    let mut current = String::new();
    for character in value.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            if let Ok(number) = current.parse() {
                result.push(number);
            }
            current.clear();
        }
    }
    if !current.is_empty() {
        if let Ok(number) = current.parse() {
            result.push(number);
        }
    }
    result
}

fn read_stage(screen: &Screen) -> Result<Option<u32>, &'static str> {
    let mut stage = None;
    for word in screen
        .words
        .iter()
        .filter(|word| word.p >= MIN_TEXT_CONFIDENCE)
    {
        let text = word.t.trim();
        let Some(number) = stage_number(text) else {
            continue;
        };
        if stage.is_some() && stage != Some(number) {
            return Err("关卡 OCR 互相冲突，停止操作");
        }
        stage = Some(number);
    }
    Ok(stage)
}

fn stage_number(value: &str) -> Option<u32> {
    for marker in ["第", "关", "层"] {
        if let Some(index) = value.find(marker) {
            let digits = value[index + marker.chars().next().unwrap().len_utf8()..]
                .chars()
                .take_while(|character| character.is_ascii_digit())
                .collect::<String>();
            if !digits.is_empty() {
                return digits.parse().ok();
            }
        }
    }
    None
}

fn settlement_confirmed(screen: &Screen) -> bool {
    let success = [
        "副本已完成",
        "秘境通关",
        "通关成功",
        "挑战成功",
        "战斗胜利",
        "恭喜通关",
    ]
    .iter()
    .any(|text| screen.has(text));
    let settlement = screen.has("结算") || screen.has("副本评分") || screen.has("奖励");
    success && settlement || screen.has("完成奖励") && (screen.has("副本") || screen.has("秘境"))
}
