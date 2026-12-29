//! OCR-only rules for low-risk single-player daily tasks.
//!
//! The module is intentionally self contained so it can be reviewed and tested
//! before wiring it into the application module tree.  Every action is derived
//! from a visible, high-confidence OCR word.  Unknown screens wait briefly or
//! fail closed.  No rule here performs payment, trade, team destruction, or an
//! external social action.

use super::engine::{Move, Task};
use super::screen::{Screen, Word};

/// Daily tasks covered by this conservative rule set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DailyTaskKind {
    /// Read the activity progress and available tiers without claiming them.
    ActiveRewards,
    GuildSignIn,
    TriviaAppreciation,
    BaicaoValley,
    ScratchCard,
}

impl DailyTaskKind {
    /// Readable aliases for callers that use a shorter task name.
    #[allow(non_upper_case_globals)]
    pub const ActivityRewards: Self = Self::ActiveRewards;
    #[allow(non_upper_case_globals)]
    pub const DailyAudit: Self = Self::ActiveRewards;
    #[allow(non_upper_case_globals)]
    pub const ActivityAudit: Self = Self::ActiveRewards;
    #[allow(non_upper_case_globals)]
    pub const GuildSign: Self = Self::GuildSignIn;
    #[allow(non_upper_case_globals)]
    pub const Trivia: Self = Self::TriviaAppreciation;
    #[allow(non_upper_case_globals)]
    pub const Baicao: Self = Self::BaicaoValley;
    #[allow(non_upper_case_globals)]
    pub const Scratch: Self = Self::ScratchCard;

    pub fn label(self) -> &'static str {
        match self {
            Self::ActiveRewards => "活跃领奖",
            Self::GuildSignIn => "帮派签到",
            Self::TriviaAppreciation => "趣闻鉴赏",
            Self::BaicaoValley => "百草谷",
            Self::ScratchCard => "刮刮乐",
        }
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::ActiveRewards => &["活跃领奖", "活跃领取", "活跃奖励", "日常盘点"],
            Self::GuildSignIn => &["帮派签到", "帮派福利", "签到"],
            Self::TriviaAppreciation => &["趣闻鉴赏", "趣闻"],
            Self::BaicaoValley => &["百草谷", "百草"],
            Self::ScratchCard => &["刮刮乐", "每日福利", "福利"],
        }
    }
}

impl std::str::FromStr for DailyTaskKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        for kind in [
            Self::ActiveRewards,
            Self::GuildSignIn,
            Self::TriviaAppreciation,
            Self::BaicaoValley,
            Self::ScratchCard,
        ] {
            if kind.aliases().iter().any(|alias| *alias == value) {
                return Ok(kind);
            }
        }
        Err(format!("不支持的单人日常：{value}"))
    }
}

/// One task object is used for one game window and one daily-task run.
#[derive(Debug)]
pub struct DailyTask {
    kind: DailyTaskKind,
    phase: Phase,
    last_fingerprint: String,
    stable_reads: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Fresh,
    GuildSignSent,
    BaicaoRewardSent,
    ScratchSent,
}

impl DailyTask {
    pub fn new(kind: DailyTaskKind) -> Self {
        Self {
            kind,
            phase: Phase::Fresh,
            last_fingerprint: String::new(),
            stable_reads: 0,
        }
    }

    pub fn kind(&self) -> DailyTaskKind {
        self.kind
    }

    fn stable(&mut self, screen: &Screen) -> bool {
        let fingerprint = screen.fingerprint();
        if fingerprint == self.last_fingerprint {
            self.stable_reads = self.stable_reads.saturating_add(1);
        } else {
            self.last_fingerprint = fingerprint;
            self.stable_reads = 1;
        }
        self.stable_reads >= 2
    }

    fn wait(&self, note: impl Into<String>) -> Option<Move> {
        Some(Move::wait(350, note))
    }

    fn tap(screen: &Screen, names: &[&str], label: &str) -> Option<Move> {
        names
            .iter()
            .find_map(|name| visible_word(screen, name))
            .map(|word| Move::tap(label, word.x, word.y))
    }
}

impl Task for DailyTask {
    fn name(&self) -> &str {
        self.kind.label()
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = unsafe_screen(screen) {
            return Some(Move::fail(reason));
        }
        match self.kind {
            DailyTaskKind::ActiveRewards => self.decide_active_rewards(screen),
            DailyTaskKind::GuildSignIn => self.decide_guild(screen),
            DailyTaskKind::TriviaAppreciation => self.decide_trivia(screen),
            DailyTaskKind::BaicaoValley => self.decide_baicao(screen),
            DailyTaskKind::ScratchCard => self.decide_scratch(screen),
        }
    }
}

impl DailyTask {
    /// Active-reward mode is an audit.  It deliberately never taps a claim
    /// button, even when a tier is available.
    fn decide_active_rewards(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("已完成") && (screen.has("活跃") || screen.has("奖励")) {
            return Some(Move::finish("活跃奖励状态已盘点，已完成"));
        }
        let evidence = screen.has("活动进度")
            || screen.has("可领奖档位")
            || screen.has("已达档位")
            || screen.has("活跃") && (screen.has("/") || screen.has("奖励"));
        if evidence {
            if self.stable(screen) {
                return Some(Move::finish("活跃奖励已完成双帧只读盘点，未领取"));
            }
            return self.wait("等待活跃进度稳定两帧");
        }
        // Opening the activity panel is harmless and gives the audit a clear
        // OCR surface.  There is no fallback click on a reward or claim word.
        if screen.tag == "MAP" {
            if let Some(move_) = Self::tap(screen, &["活动"], "打开活动面板") {
                return Some(move_);
            }
        }
        self.wait("等待活动进度或可领奖档位 OCR")
    }

    fn decide_guild(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("未加入帮派") || screen.has("加入帮派") {
            return Some(Move::fail("未核实帮派归属，停止签到"));
        }
        if screen.has("已签到") || screen.has("签到成功") {
            return Some(Move::finish("帮派签到结果已确认"));
        }
        if self.phase == Phase::GuildSignSent {
            return self.wait("等待帮派签到结果");
        }
        // The welfare/dividend panels can contain a claim or currency action.
        // Stop before entering an ambiguous panel instead of guessing a button.
        if screen.has("分红") || screen.has("领取") || screen.has("兑换") {
            return Some(Move::fail("帮派页面出现分红或领取操作，无法安全核实"));
        }
        if let Some(move_) = Self::tap(screen, &["帮派福利"], "打开帮派福利") {
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["帮派"], "打开帮派页面") {
            return Some(move_);
        }
        if let Some(sign) = visible_word(screen, "签到") {
            self.phase = Phase::GuildSignSent;
            return Some(Move::tap("帮派签到", sign.x, sign.y));
        }
        self.wait("等待帮派页面或签到按钮")
    }

    fn decide_trivia(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("点赞") || screen.has("赞") || screen.has("关注") || screen.has("公开")
        {
            return Some(Move::fail("趣闻鉴赏涉及外部点赞或关注，停止等待人工确认"));
        }
        if screen.has("趣闻") && screen.has("已完成") || screen.has("次数已满") {
            return Some(Move::finish("趣闻鉴赏已完成"));
        }
        if let Some(move_) = activity_join(screen, &["趣闻鉴赏", "趣闻"], "进入趣闻鉴赏")
        {
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["趣闻鉴赏"], "选择趣闻鉴赏") {
            return Some(move_);
        }
        if screen.has("活动") && screen.tag == "MAP" {
            return Self::tap(screen, &["活动"], "打开活动面板")
                .or_else(|| self.wait("等待趣闻鉴赏活动行"));
        }
        // No action is taken on article, heart, or follow controls.  A page
        // without a stable, known entry is left for manual review.
        if screen.has("趣闻") {
            return Some(Move::fail("趣闻页面未见安全入口，停止等待人工核实"));
        }
        self.wait("等待趣闻鉴赏入口")
    }

    fn decide_baicao(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("百草谷") && screen.has("已完成") || screen.has("百草谷完成") {
            return Some(Move::finish("百草谷完成状态已确认"));
        }
        if self.phase == Phase::BaicaoRewardSent {
            if screen.has("领取成功") || screen.has("奖励已领取") {
                return Some(Move::finish("百草谷奖励结果已确认"));
            }
            return self.wait("等待百草谷奖励结果");
        }
        if screen.has("百草谷奖励") {
            if let Some(move_) = Self::tap(screen, &["确定"], "确认百草谷奖励") {
                self.phase = Phase::BaicaoRewardSent;
                return Some(move_);
            }
            return self.wait("等待百草谷奖励确认按钮");
        }
        if let Some(move_) = Self::tap(screen, &["进入百草谷", "开始百草谷"], "进入百草谷")
        {
            return Some(move_);
        }
        if let Some(move_) = activity_join(screen, &["百草谷", "百草"], "进入百草谷") {
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["点神木"], "选择百草谷神木") {
            return Some(move_);
        }
        if screen.has("活动") && screen.tag == "MAP" {
            return Self::tap(screen, &["活动"], "打开活动面板")
                .or_else(|| self.wait("等待百草谷活动行"));
        }
        if screen.has("百草谷") {
            return Some(Move::fail("百草谷页面未见可核实的安全按钮"));
        }
        self.wait("等待百草谷入口")
    }

    fn decide_scratch(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("今日已刮") || screen.has("次数已用完") || screen.has("刮奖成功")
        {
            return Some(Move::finish("刮刮乐次数或结果已确认"));
        }
        if self.phase == Phase::ScratchSent {
            return self.wait("等待刮刮乐结果稳定");
        }
        if screen.has("福利") && screen.has("领取") {
            return Some(Move::fail("福利页面出现领取操作，无法安全核实"));
        }
        if let Some(move_) = Self::tap(screen, &["刮奖"], "刮刮乐") {
            self.phase = Phase::ScratchSent;
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["开刮刮乐", "打开刮刮乐"], "打开刮刮乐")
        {
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["每日福利"], "打开每日福利") {
            return Some(move_);
        }
        if screen.tag == "MAP" {
            if let Some(move_) = Self::tap(screen, &["福利"], "打开福利") {
                return Some(move_);
            }
        }
        if screen.has("刮刮乐") {
            return Some(Move::fail("刮刮乐页面未见可核实的安全按钮"));
        }
        self.wait("等待刮刮乐入口")
    }
}

const BLOCKED: &[&str] = &[
    "支付",
    "付款",
    "充值",
    "仙玉",
    "金币",
    "交易",
    "摆摊",
    "验证码",
    "密码",
    "扫码",
    "登录",
    "购买",
    "扣除",
    "押金",
    "退出队伍",
    "离队",
    "踢出队伍",
    "解散队伍",
    "队伍解散",
    "队长转让",
    "邀请入队",
];

fn unsafe_screen(screen: &Screen) -> Option<String> {
    BLOCKED
        .iter()
        .find(|word| screen.has(word))
        .map(|word| format!("检测到{}安全风险，停止等待人工核实", word))
}

fn visible_word<'a>(screen: &'a Screen, text: &str) -> Option<&'a Word> {
    screen
        .words
        .iter()
        .filter(|word| word.p >= 880 && word.t.trim() == text)
        .max_by_key(|word| word.p)
}

fn activity_join(screen: &Screen, titles: &[&str], label: &str) -> Option<Move> {
    let title = titles
        .iter()
        .filter_map(|text| screen.find_like(text, 880))
        .max_by_key(|word| word.p)?;
    let button = screen
        .words
        .iter()
        .filter(|word| word.p >= 880 && word.t.trim() == "参加")
        .filter(|word| (word.y - title.y).abs() <= 30 && (word.x - title.x).abs() <= 360)
        .min_by_key(|word| (word.y - title.y).abs() + (word.x - title.x).abs())?;
    Some(Move::tap(label, button.x, button.y))
}

#[cfg(test)]
mod tests {
    use super::Word;
    use super::*;

    fn screen(tag: &str, words: &[(&str, i32, i32)]) -> Screen {
        Screen {
            tag: tag.into(),
            words: words
                .iter()
                .map(|(t, x, y)| Word {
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
    fn parses_all_daily_kinds() {
        assert_eq!("活跃领奖".parse(), Ok(DailyTaskKind::ActiveRewards));
        assert_eq!("帮派签到".parse(), Ok(DailyTaskKind::GuildSignIn));
        assert_eq!("趣闻鉴赏".parse(), Ok(DailyTaskKind::TriviaAppreciation));
        assert_eq!("百草谷".parse(), Ok(DailyTaskKind::BaicaoValley));
        assert_eq!("刮刮乐".parse(), Ok(DailyTaskKind::ScratchCard));
    }

    #[test]
    fn active_rewards_is_read_only_and_never_taps_claim() {
        let mut task = DailyTask::new(DailyTaskKind::ActiveRewards);
        let frame = screen(
            "LIST",
            &[
                ("活动进度", 300, 100),
                ("活跃 60/100", 400, 200),
                ("领取", 700, 200),
            ],
        );
        assert!(matches!(
            task.decide(&frame).unwrap().kind,
            super::super::engine::MoveKind::Wait
        ));
        let move_ = task.decide(&frame).unwrap();
        assert!(matches!(move_.kind, super::super::engine::MoveKind::Finish));
    }

    #[test]
    fn dangerous_word_fails_closed() {
        let mut task = DailyTask::new(DailyTaskKind::GuildSignIn);
        let move_ = task
            .decide(&screen("OTHER", &[("交易", 400, 300)]))
            .unwrap();
        assert!(matches!(move_.kind, super::super::engine::MoveKind::Fail));
    }
}
