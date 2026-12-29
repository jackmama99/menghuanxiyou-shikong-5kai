//! 低风险的 Native 活动入口状态机。
//!
//! 这个模块只处理已经识别、可以由一个明确的“参加”或“签到”入口
//! 进入的活动。进入活动以后只等待可核实的结果，不猜测下一步按钮。
//! 活跃奖励领取、支付、交易、社交点赞和队伍破坏都不在这里执行。

use crate::engine::{Move, Task};
use crate::screen::{Screen, Word};
use std::str::FromStr;

/// Native 活动入口目录。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeTaskKind {
    /// 福利页的签到入口，允许点击明确的“签到”。
    WelfareSignIn,
    /// 帮派福利里的签到入口。
    GuildSignIn,
    /// 活动列表中的帮派任务入口。
    GuildMission,
    /// 活动列表中的百草谷入口。
    BaicaoValley,
    /// 活动列表中的迷魂塔入口。
    MistTower,
    /// 活动列表中的门派闯关入口。
    SchoolChallenge,
    /// 活动列表中的召唤灵梦境入口。
    DreamRealm,
    /// 活动列表中的九黎演武入口。
    JiuliArena,
    /// 活动列表中的帮派迷阵入口。
    GuildMaze,
    /// 活动列表中的捉鬼任务入口。
    GhostTask,
}

impl NativeTaskKind {
    pub const ALL: &'static [Self] = &[
        Self::WelfareSignIn,
        Self::GuildSignIn,
        Self::GuildMission,
        Self::BaicaoValley,
        Self::MistTower,
        Self::SchoolChallenge,
        Self::DreamRealm,
        Self::JiuliArena,
        Self::GuildMaze,
        Self::GhostTask,
    ];

    pub fn entry(self) -> &'static str {
        match self {
            Self::WelfareSignIn => "fuli_qiandao",
            Self::GuildSignIn => "bangpai_qiandao",
            Self::GuildMission => "bangpai_renwu",
            Self::BaicaoValley => "baicaogu",
            Self::MistTower => "mihunta",
            Self::SchoolChallenge => "menpaichuangguan",
            Self::DreamRealm => "haidi",
            Self::JiuliArena => "jiuliyanwu",
            Self::GuildMaze => "bangpaimizhen",
            Self::GhostTask => "zhuoguirenwu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WelfareSignIn => "福利签到",
            Self::GuildSignIn => "帮派签到",
            Self::GuildMission => "帮派任务",
            Self::BaicaoValley => "百草谷",
            Self::MistTower => "迷魂塔",
            Self::SchoolChallenge => "门派闯关",
            Self::DreamRealm => "召唤灵梦境",
            Self::JiuliArena => "九黎演武",
            Self::GuildMaze => "帮派迷阵",
            Self::GhostTask => "捉鬼任务",
        }
    }

    /// 仅用于活动列表中的 OCR 匹配，不把模糊的“活动”当成任务标题。
    fn titles(self) -> &'static [&'static str] {
        match self {
            Self::WelfareSignIn => &["福利签到", "每日福利"],
            Self::GuildSignIn => &["帮派签到", "帮派福利"],
            Self::GuildMission => &["帮派任务"],
            Self::BaicaoValley => &["百草谷", "百草"],
            Self::MistTower => &["迷魂塔"],
            Self::SchoolChallenge => &["门派闯关"],
            Self::DreamRealm => &["召唤灵梦境", "海底梦境"],
            Self::JiuliArena => &["九黎演武"],
            Self::GuildMaze => &["帮派迷阵"],
            Self::GhostTask => &["捉鬼任务"],
        }
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::WelfareSignIn => &["福利签到", "每日福利", "福利"],
            Self::GuildSignIn => &["帮派签到", "帮派福利", "签到"],
            Self::GuildMission => &["帮派任务", "帮派日常"],
            Self::BaicaoValley => &["百草谷", "百草"],
            Self::MistTower => &["迷魂塔"],
            Self::SchoolChallenge => &["门派闯关"],
            Self::DreamRealm => &["召唤灵梦境", "海底梦境", "海底"],
            Self::JiuliArena => &["九黎演武", "九黎"],
            Self::GuildMaze => &["帮派迷阵", "迷阵"],
            Self::GhostTask => &["捉鬼任务", "捉鬼"],
        }
    }
}

impl FromStr for NativeTaskKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        NativeTaskKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.aliases().contains(&value))
            .ok_or_else(|| format!("未识别 Native 活动：{value}"))
    }
}

/// Native 入口的内部阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Fresh,
    SignSent,
    EntrySent,
}

/// 一个窗口的一次 Native 活动运行器。
#[derive(Debug)]
pub struct NativeTask {
    kind: NativeTaskKind,
    phase: Phase,
}

impl NativeTask {
    pub fn new(kind: NativeTaskKind) -> Self {
        Self {
            kind,
            phase: Phase::Fresh,
        }
    }

    pub fn kind(&self) -> NativeTaskKind {
        self.kind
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

impl Task for NativeTask {
    fn name(&self) -> &str {
        self.kind.label()
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = unsafe_screen(screen) {
            return Some(Move::fail(reason));
        }
        match self.kind {
            NativeTaskKind::WelfareSignIn => self.decide_welfare(screen),
            NativeTaskKind::GuildSignIn => self.decide_guild_sign(screen),
            NativeTaskKind::GuildMission => self.decide_entry(screen),
            NativeTaskKind::BaicaoValley
            | NativeTaskKind::MistTower
            | NativeTaskKind::SchoolChallenge
            | NativeTaskKind::DreamRealm
            | NativeTaskKind::JiuliArena
            | NativeTaskKind::GuildMaze
            | NativeTaskKind::GhostTask => self.decide_entry(screen),
        }
    }
}

impl NativeTask {
    fn decide_welfare(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("已签到") || screen.has("签到成功") || screen.has("今日已签到") {
            return Some(Move::finish("福利签到结果已确认"));
        }
        if self.phase == Phase::SignSent {
            return self.wait("等待福利签到结果");
        }
        // 福利页常同时出现领取、兑换或抽奖。无法确定时停止，不点领取。
        if screen.has("领取") || screen.has("兑换") || screen.has("抽奖") {
            return Some(Move::fail("福利页出现领取或兑换操作，停止等待人工核实"));
        }
        if let Some(sign) = visible_word(screen, "签到") {
            if screen.has("福利") || screen.has("每日") {
                self.phase = Phase::SignSent;
                return Some(Move::tap("福利签到", sign.x, sign.y));
            }
        }
        if screen.tag == "MAP" {
            if let Some(move_) = Self::tap(screen, &["福利签到", "每日福利"], "打开福利签到")
            {
                return Some(move_);
            }
            if let Some(move_) = Self::tap(screen, &["福利"], "打开福利") {
                return Some(move_);
            }
        }
        self.wait("等待福利签到入口或结果")
    }

    fn decide_guild_sign(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("未加入帮派") || screen.has("加入帮派") {
            return Some(Move::fail("未核实帮派归属，停止签到"));
        }
        if screen.has("已签到") || screen.has("签到成功") || screen.has("今日已签到") {
            return Some(Move::finish("帮派签到结果已确认"));
        }
        if self.phase == Phase::SignSent {
            return self.wait("等待帮派签到结果");
        }
        if screen.has("分红") || screen.has("领取") || screen.has("兑换") {
            return Some(Move::fail("帮派页面出现分红或领取操作，停止等待人工核实"));
        }
        // 若同一帧已经有签到按钮，优先点击它，避免重复打开当前面板。
        if let Some(sign) = visible_word(screen, "签到") {
            self.phase = Phase::SignSent;
            return Some(Move::tap("帮派签到", sign.x, sign.y));
        }
        if let Some(move_) = Self::tap(screen, &["帮派福利"], "打开帮派福利") {
            return Some(move_);
        }
        if let Some(move_) = Self::tap(screen, &["帮派"], "打开帮派页面") {
            return Some(move_);
        }
        self.wait("等待帮派页面或签到按钮")
    }

    fn decide_entry(&mut self, screen: &Screen) -> Option<Move> {
        if screen.has("已参加")
            || screen.has("报名成功")
            || screen.has("参加成功")
            || screen.has("活动中")
        {
            return Some(Move::finish(format!("{}入口结果已确认", self.kind.label())));
        }
        if self.phase == Phase::EntrySent {
            return self.wait(format!("等待{}入口结果", self.kind.label()));
        }
        // 这些词出现在活动详情时，后续点击可能消费或改变资产，交回人工。
        if screen.has("领取") || screen.has("奖励") || screen.has("确定") {
            return Some(Move::fail(format!(
                "{}页面出现结果或奖励按钮，停止等待人工核实",
                self.kind.label()
            )));
        }
        if let Some(move_) = activity_join(screen, self.kind.titles(), self.kind.label()) {
            self.phase = Phase::EntrySent;
            return Some(move_);
        }
        // 列表上出现了参加按钮，却没有本模块认可的标题，不能猜活动。
        if visible_word(screen, "参加").is_some()
            && (screen.tag == "LIST" || screen.tag == "ACTIVITY" || screen.tag == "活动")
        {
            return Some(Move::fail("活动标题未识别，停止等待人工核实"));
        }
        if screen.tag == "MAP" {
            if let Some(move_) = Self::tap(screen, &["活动"], "打开活动列表") {
                return Some(move_);
            }
        }
        self.wait(format!("等待{}活动入口", self.kind.label()))
    }
}

/// 与旧版 NativeRuns 对齐的只读目录帮助器。
pub struct NativeRuns;

impl NativeRuns {
    pub const NAMES: &'static [&'static str] = &[
        "福利签到",
        "帮派签到",
        "帮派任务",
        "百草谷",
        "迷魂塔",
        "门派闯关",
        "召唤灵梦境",
        "九黎演武",
        "帮派迷阵",
        "捉鬼任务",
    ];

    pub fn names() -> &'static [&'static str] {
        Self::NAMES
    }

    pub fn entry(name: &str) -> Option<&'static str> {
        Self::from_name(name).ok().map(NativeTaskKind::entry)
    }

    pub fn page(task: NativeTaskKind) -> usize {
        match task {
            NativeTaskKind::WelfareSignIn
            | NativeTaskKind::GuildSignIn
            | NativeTaskKind::GuildMission => 1,
            _ => 2,
        }
    }

    pub fn from_name(name: &str) -> Result<NativeTaskKind, String> {
        NativeTaskKind::from_str(name)
    }

    pub fn is_supported(name: &str) -> bool {
        Self::from_name(name).is_ok()
    }
}

/// 轻量的任务面板数据，不依赖 GUI。用于给 MgPanel27 一类面板提供安全目录。
pub struct MgPanel27;

impl MgPanel27 {
    pub fn safe_entries() -> &'static [&'static str] {
        NativeRuns::names()
    }

    pub fn blocked_entries() -> &'static [&'static str] {
        &[
            "活跃领奖",
            "点赞",
            "交易",
            "出售",
            "退出队伍",
            "解散队伍",
            "踢出队伍",
        ]
    }
}

const BLOCKED: &[&str] = &[
    "支付",
    "付款",
    "充值",
    "仙玉",
    "金币",
    "点赞",
    "关注",
    "公开",
    "交易",
    "摆摊",
    "出售",
    "售卖",
    "商会",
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
        .filter(|word| (word.y - title.y).abs() <= 36 && (word.x - title.x).abs() <= 360)
        .min_by_key(|word| (word.y - title.y).abs() + (word.x - title.x).abs())?;
    Some(Move::tap(label, button.x, button.y))
}
