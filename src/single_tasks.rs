//! 单窗口日常任务。
//!
//! 这里的规则只根据 `Screen::words` 中已经被 OCR 读到的文字作决定。
//! 不猜坐标，不发送快捷键，也不替用户处理支付、交易、验证码或队伍状态。

use super::engine::{Move, Task};
use super::screen::{Screen, Word};
use std::collections::HashMap;

/// 当前支持的单窗口任务。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SingleTaskKind {
    TreasureMap,
    SanjieQuiz,
    ImperialExam,
}

impl SingleTaskKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::TreasureMap => "宝图任务",
            Self::SanjieQuiz => "三界奇缘",
            Self::ImperialExam => "科举乡试",
        }
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::TreasureMap => &["宝图任务", "宝图"],
            Self::SanjieQuiz => &["三界奇缘", "三界"],
            Self::ImperialExam => &["科举乡试", "科举"],
        }
    }
}

impl std::str::FromStr for SingleTaskKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        for kind in [Self::TreasureMap, Self::SanjieQuiz, Self::ImperialExam] {
            if kind.aliases().iter().any(|alias| *alias == value) {
                return Ok(kind);
            }
        }
        Err(format!("不支持的单人任务：{value}"))
    }
}

/// 统一的单窗口任务入口。
pub struct SingleTask {
    kind: SingleTaskKind,
    treasure: TreasureMapTask,
    quiz: QuizTask,
}

impl SingleTask {
    pub fn new(kind: SingleTaskKind) -> Self {
        Self {
            kind,
            treasure: TreasureMapTask::default(),
            quiz: QuizTask::new(kind),
        }
    }

    pub fn kind(&self) -> SingleTaskKind {
        self.kind
    }

    /// 给三界或科举任务装入“题面 -> 唯一选项”的离线题库。
    pub fn with_answers(mut self, answers: HashMap<String, String>) -> Self {
        self.quiz = self.quiz.with_answers(answers);
        self
    }
}

impl Task for SingleTask {
    fn name(&self) -> &str {
        self.kind.label()
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        match self.kind {
            SingleTaskKind::TreasureMap => self.treasure.decide(screen),
            SingleTaskKind::SanjieQuiz | SingleTaskKind::ImperialExam => self.quiz.decide(screen),
        }
    }
}

/// 宝图任务的安全状态机。
#[derive(Default)]
pub struct TreasureMapTask {
    entered: bool,
    used_since_read: bool,
}

impl TreasureMapTask {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&mut self, screen: &Screen) -> Option<Move> {
        if screen.tag == "LIST" {
            if let Some(done) = completion_button(screen, SingleTaskKind::TreasureMap) {
                return Some(Move::finish(format!("{} 已完成", done.t)));
            }
            if let Some(action) = activity_join(screen, SingleTaskKind::TreasureMap) {
                self.entered = true;
                return Some(action);
            }
            return Some(Move::wait(400, "等待宝图任务活动行"));
        }
        if let Some(button) = best_word(screen, |word| word.t == "活动") {
            return Some(Move::tap("活动", button.x, button.y));
        }
        None
    }
}

impl Task for TreasureMapTask {
    fn name(&self) -> &str {
        "宝图任务"
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = unsafe_screen(screen) {
            return Some(Move::fail(reason));
        }
        if explicit_finish(screen, SingleTaskKind::TreasureMap) {
            return Some(Move::finish("宝图任务结算已确认"));
        }
        if screen.tag == "FIGHT" || screen.has("战斗中") || screen.has("挖宝中") {
            return Some(Move::wait(700, "宝图战斗或移动中，等待画面稳定"));
        }
        if screen.tag == "LIST" || (!self.entered && screen.tag == "MAP" && screen.has("活动")) {
            if let Some(action) = self.entry(screen) {
                return Some(action);
            }
        }

        // 右下角快捷卡和背包物品都必须同时读到“藏宝图”和“使用”。
        // 高级图、特殊图以及未确认的物品详情永远不进入点击分支。
        if !self.used_since_read && ordinary_map(screen) && screen.has("使用") {
            if let Some(use_word) = best_word(screen, |word| word.t == "使用") {
                self.entered = true;
                self.used_since_read = true;
                return Some(Move::tap("使用", use_word.x, use_word.y));
            }
        }
        if screen.tag == "MAP" && !self.used_since_read {
            if let Some(bag) = best_word(screen, |word| word.t == "包裹") {
                return Some(Move::tap("包裹", bag.x, bag.y));
            }
        }
        if self.used_since_read {
            // 使用后只等待下一个快捷卡、战斗或明确结算，不重复点同一画面。
            if screen.has("藏宝图") && screen.has("使用") {
                return Some(Move::wait(650, "等待上一张宝图消失，避免重复使用"));
            }
            self.used_since_read = false;
            return Some(Move::wait(500, "等待宝图落点或战斗结果"));
        }
        Some(Move::wait(500, "等待可核实的普通藏宝图按钮"))
    }
}

/// 三界奇缘和科举乡试共用的问答任务。
pub struct QuizTask {
    kind: SingleTaskKind,
    answers: HashMap<String, String>,
    last_question: String,
    last_fingerprint: String,
    stable_reads: u8,
    answered: bool,
}

impl QuizTask {
    pub fn new(kind: SingleTaskKind) -> Self {
        Self {
            kind,
            answers: HashMap::new(),
            last_question: String::new(),
            last_fingerprint: String::new(),
            stable_reads: 0,
            answered: false,
        }
    }

    pub fn with_answers(mut self, answers: HashMap<String, String>) -> Self {
        self.answers = answers
            .into_iter()
            .map(|(question, answer)| (normalize(&question), normalize(&answer)))
            .collect();
        self
    }

    fn entry(&self, screen: &Screen) -> Option<Move> {
        if screen.tag == "LIST" {
            if let Some(done) = completion_button(screen, self.kind) {
                return Some(Move::finish(format!("{} 已完成", done.t)));
            }
            return activity_join(screen, self.kind)
                .or_else(|| Some(Move::wait(400, format!("等待{}活动行", self.kind.label()))));
        }
        best_word(screen, |word| word.t == "活动")
            .map(|button| Move::tap("活动", button.x, button.y))
    }
}

impl Task for QuizTask {
    fn name(&self) -> &str {
        self.kind.label()
    }

    fn decide(&mut self, screen: &Screen) -> Option<Move> {
        if let Some(reason) = unsafe_screen(screen) {
            return Some(Move::fail(reason));
        }
        if explicit_finish(screen, self.kind) || screen.has("答题结束") || screen.has("结算")
        {
            return Some(Move::finish(format!("{} 结算已确认", self.kind.label())));
        }
        if screen.has("回答错误") || screen.has("答错") || screen.has("失败") {
            return Some(Move::fail(format!(
                "{} 答题失败，停止继续点击",
                self.kind.label()
            )));
        }
        if screen.tag == "LIST" || (!is_question(screen) && screen.has("活动")) {
            return self.entry(screen);
        }
        if screen.tag == "FIGHT" || screen.has("加载") || screen.has("请稍候") {
            return Some(Move::wait(600, "等待问答画面稳定"));
        }

        let Some(question) = question_text(screen) else {
            return Some(Move::wait(500, "等待完整题面和选项"));
        };
        let fingerprint = screen.fingerprint();
        if self.last_fingerprint == fingerprint {
            self.stable_reads = self.stable_reads.saturating_add(1);
        } else {
            self.last_fingerprint = fingerprint;
            self.stable_reads = 1;
            self.last_question.clear();
            self.answered = false;
        }
        self.last_question = question.clone();
        if self.stable_reads < 2 {
            return Some(Move::wait(350, "等待题面和选项稳定两帧"));
        }
        if self.answered {
            return Some(Move::wait(500, "等待答题结果"));
        }
        let Some(answer) = self.answers.get(&normalize(&question)) else {
            return Some(Move::fail(format!(
                "{} 题面无唯一离线答案，停止",
                self.kind.label()
            )));
        };
        let options = answer_words(screen);
        let matches = options
            .iter()
            .filter(|word| normalize(&word.t) == *answer || normalize(&word.t).contains(answer))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Some(Move::fail("问答选项不唯一或未读清，停止"));
        }
        self.answered = true;
        Some(Move::tap("选择答案", matches[0].x, matches[0].y))
    }
}

fn unsafe_screen(screen: &Screen) -> Option<String> {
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
        "购买",
        "扣除",
        "押金",
        "高级藏宝图",
        "特殊藏宝图",
        "离队",
        "退出队伍",
        "踢出队伍",
        "解散队伍",
        "队长转让",
        "队伍解散",
        "邀请入队",
    ];
    BLOCKED
        .iter()
        .find(|word| screen.has(word))
        .map(|word| format!("检测到{}安全风险，停止等待人工核实", word))
}

fn explicit_finish(screen: &Screen, kind: SingleTaskKind) -> bool {
    ["任务完成", "活动完成", "完成奖励", "答题完成"]
        .iter()
        .any(|word| screen.has(word))
        || (kind.aliases().iter().any(|alias| screen.has(alias)) && screen.has("已完成"))
}

fn ordinary_map(screen: &Screen) -> bool {
    screen.has("藏宝图")
        && !screen.has("高级藏宝图")
        && !screen.has("特殊藏宝图")
        && !screen.has("藏宝图碎片")
}

fn is_question(screen: &Screen) -> bool {
    let has_number = screen
        .words
        .iter()
        .any(|word| word.t.contains('第') && word.t.contains('题'));
    has_number || screen.has("问题") || screen.has("题目") || screen.has("选项")
}

fn question_text(screen: &Screen) -> Option<String> {
    let words = screen
        .words
        .iter()
        .filter(|word| word.p >= 850 && word.y >= 90 && word.y <= 300)
        .filter(|word| !is_control_word(&word.t))
        .filter(|word| !word.t.contains('第') && word.t != "题目")
        .map(|word| word.t.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>();
    if words.is_empty() || !is_question(screen) {
        return None;
    }
    Some(words.join(" "))
}

fn answer_words(screen: &Screen) -> Vec<&Word> {
    screen
        .words
        .iter()
        .filter(|word| word.p >= 850 && word.y >= 250 && word.y <= 590)
        .filter(|word| !is_control_word(&word.t))
        .filter(|word| !word.t.contains('第') && !word.t.contains("题目"))
        .collect()
}

fn is_control_word(value: &str) -> bool {
    [
        "活动",
        "包裹",
        "任务",
        "队伍",
        "聊天",
        "确定",
        "取消",
        "下一题",
        "提交",
    ]
    .iter()
    .any(|word| value == *word)
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '：' | ':' | '、' | '.' | '．'))
        .collect::<String>()
        .to_lowercase()
}

fn best_word<F>(screen: &Screen, predicate: F) -> Option<&Word>
where
    F: Fn(&Word) -> bool,
{
    screen
        .words
        .iter()
        .filter(|word| word.p >= 880 && predicate(word))
        .max_by_key(|word| word.p)
}

fn activity_join(screen: &Screen, kind: SingleTaskKind) -> Option<Move> {
    let title = kind
        .aliases()
        .iter()
        .filter_map(|alias| screen.find_like(alias, 880))
        .max_by_key(|word| word.p)?;
    let button = screen
        .words
        .iter()
        .filter(|word| word.p >= 880 && word.t == "参加")
        .filter(|word| (word.y - title.y).abs() <= 28 && (word.x - title.x).abs() <= 360)
        .min_by_key(|word| (word.y - title.y).abs() + (word.x - title.x).abs())?;
    Some(Move::tap("参加", button.x, button.y))
}

fn completion_button(screen: &Screen, kind: SingleTaskKind) -> Option<&Word> {
    let title = kind
        .aliases()
        .iter()
        .filter_map(|alias| screen.find_like(alias, 880))
        .max_by_key(|word| word.p)?;
    screen
        .words
        .iter()
        .filter(|word| word.p >= 880 && ["已完成", "次数已满", "完成"].contains(&word.t.as_str()))
        .find(|word| (word.y - title.y).abs() <= 30 && (word.x - title.x).abs() <= 270)
}
