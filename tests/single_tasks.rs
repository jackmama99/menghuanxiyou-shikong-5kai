use std::collections::HashMap;

use wuji30_rust::{
    engine::MoveKind,
    screen::Word,
    single_tasks::{SingleTask, SingleTaskKind, TreasureMapTask},
    Screen, Task,
};

fn screen(tag: &str, words: &[(&str, i32, i32)]) -> Screen {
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
fn parses_supported_single_tasks_and_rejects_unknown() {
    assert_eq!("宝图".parse(), Ok(SingleTaskKind::TreasureMap));
    assert_eq!("三界奇缘".parse(), Ok(SingleTaskKind::SanjieQuiz));
    assert_eq!("科举乡试".parse(), Ok(SingleTaskKind::ImperialExam));
    assert!("捉鬼".parse::<SingleTaskKind>().is_err());
    assert_eq!(
        SingleTask::new(SingleTaskKind::SanjieQuiz).kind(),
        SingleTaskKind::SanjieQuiz
    );
}

#[test]
fn activity_join_pairs_the_same_row() {
    let mut task = SingleTask::new(SingleTaskKind::TreasureMap);
    let move_ = task
        .decide(&screen(
            "LIST",
            &[
                ("宝图任务", 340, 220),
                ("参加", 650, 220),
                ("三界奇缘", 340, 300),
                ("参加", 650, 300),
            ],
        ))
        .unwrap();
    assert_eq!(move_.name, "参加");
    assert_eq!((move_.x, move_.y), (650, 220));
}

#[test]
fn treasure_uses_only_a_visible_ordinary_map_button() {
    let mut task = TreasureMapTask::new();
    let open = task.decide(&screen("MAP", &[("包裹", 883, 598)])).unwrap();
    assert_eq!(open.name, "包裹");
    let use_map = task
        .decide(&screen(
            "BAG",
            &[("藏宝图", 330, 260), ("使用", 380, 420), ("丢弃", 230, 420)],
        ))
        .unwrap();
    assert_eq!(use_map.name, "使用");
    assert!(matches!(use_map.kind, MoveKind::Tap));
    let repeated = task
        .decide(&screen(
            "BAG",
            &[("藏宝图", 330, 260), ("使用", 380, 420), ("丢弃", 230, 420)],
        ))
        .unwrap();
    assert!(matches!(repeated.kind, MoveKind::Wait));
    let blocked = task
        .decide(&screen(
            "BAG",
            &[("高级藏宝图", 330, 260), ("使用", 380, 420)],
        ))
        .unwrap();
    assert!(matches!(blocked.kind, MoveKind::Fail));
}

#[test]
fn safety_gate_stops_payment_trade_captcha_and_party_damage() {
    for word in ["支付", "交易", "验证码", "退出队伍"] {
        let mut task = SingleTask::new(SingleTaskKind::TreasureMap);
        let move_ = task.decide(&screen("OTHER", &[(word, 400, 300)])).unwrap();
        assert!(matches!(move_.kind, MoveKind::Fail), "{word}");
    }
}

#[test]
fn quiz_waits_for_two_stable_frames_before_clicking_known_answer() {
    let mut answers = HashMap::new();
    answers.insert("天气如何".into(), "晴天".into());
    let mut task = SingleTask::new(SingleTaskKind::SanjieQuiz).with_answers(answers);
    let frame = screen(
        "QUIZ",
        &[
            ("第1题", 400, 120),
            ("题目", 400, 160),
            ("天气如何", 400, 200),
            ("晴天", 400, 360),
            ("雨天", 400, 420),
        ],
    );
    let first = task.decide(&frame).unwrap();
    assert!(matches!(first.kind, MoveKind::Wait));
    let second = task.decide(&frame).unwrap();
    assert_eq!(second.name, "选择答案");
    assert_eq!((second.x, second.y), (400, 360));
}

#[test]
fn unclear_quiz_stops_after_stable_question_without_answer() {
    let mut task = SingleTask::new(SingleTaskKind::ImperialExam);
    let frame = screen(
        "QUIZ",
        &[
            ("第十题", 400, 120),
            ("题目", 400, 160),
            ("看不清的题面", 400, 200),
            ("甲", 400, 360),
            ("乙", 400, 420),
        ],
    );
    assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Wait));
    assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Fail));
}
