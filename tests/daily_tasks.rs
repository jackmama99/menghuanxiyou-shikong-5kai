//! Offline OCR tests for the conservative daily-task rules.
//!
use wuji30_rust::daily_tasks::{DailyTask, DailyTaskKind};
use wuji30_rust::engine::MoveKind;
use wuji30_rust::screen::{Screen, Word};
use wuji30_rust::Task;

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
fn active_rewards_audit_finishes_after_two_identical_frames_without_claiming() {
    let mut task = DailyTask::new(DailyTaskKind::ActiveRewards);
    let frame = screen(
        "LIST",
        &[
            ("活动进度", 300, 100),
            ("活跃60/100", 400, 200),
            ("可领奖档位", 420, 240),
            ("领取", 700, 240),
        ],
    );
    assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Wait));
    let second = task.decide(&frame).unwrap();
    assert!(matches!(second.kind, MoveKind::Finish));
}

#[test]
fn guild_sign_in_clicks_only_visible_sign_button_then_requires_proof() {
    let mut task = DailyTask::new(DailyTaskKind::GuildSignIn);
    let sign = task
        .decide(&screen(
            "GUILD",
            &[("帮派福利", 450, 180), ("签到", 700, 430)],
        ))
        .unwrap();
    assert_eq!(sign.name, "打开帮派福利");

    let sign = task
        .decide(&screen("GUILD", &[("签到", 700, 430)]))
        .unwrap();
    assert_eq!(sign.name, "帮派签到");
    assert!(matches!(sign.kind, MoveKind::Tap));

    let waiting = task
        .decide(&screen("GUILD", &[("签到", 700, 430)]))
        .unwrap();
    assert!(matches!(waiting.kind, MoveKind::Wait));
    let done = task
        .decide(&screen("GUILD", &[("签到成功", 450, 250)]))
        .unwrap();
    assert!(matches!(done.kind, MoveKind::Finish));
}

#[test]
fn trivia_refuses_external_like_and_follow_actions() {
    for word in ["点赞", "关注", "公开"] {
        let mut task = DailyTask::new(DailyTaskKind::TriviaAppreciation);
        let move_ = task
            .decide(&screen("NEWS", &[("趣闻鉴赏", 400, 120), (word, 700, 420)]))
            .unwrap();
        assert!(matches!(move_.kind, MoveKind::Fail), "{word}");
    }
}

#[test]
fn entry_buttons_are_paired_with_the_same_ocr_row() {
    let mut task = DailyTask::new(DailyTaskKind::TriviaAppreciation);
    let move_ = task
        .decide(&screen(
            "LIST",
            &[
                ("趣闻鉴赏", 350, 220),
                ("参加", 650, 220),
                ("别的活动", 350, 300),
                ("参加", 650, 300),
            ],
        ))
        .unwrap();
    assert_eq!(move_.name, "进入趣闻鉴赏");
    assert_eq!((move_.x, move_.y), (650, 220));
}

#[test]
fn baicao_enters_and_confirms_only_a_named_reward_dialog() {
    let mut task = DailyTask::new(DailyTaskKind::BaicaoValley);
    let enter = task
        .decide(&screen("LIST", &[("百草谷", 350, 220), ("参加", 650, 220)]))
        .unwrap();
    assert_eq!(enter.name, "进入百草谷");

    let reward = task
        .decide(&screen(
            "HERB",
            &[("百草谷奖励", 460, 220), ("确定", 460, 480)],
        ))
        .unwrap();
    assert_eq!(reward.name, "确认百草谷奖励");
    assert!(matches!(reward.kind, MoveKind::Tap));
    let waiting = task
        .decide(&screen("HERB", &[("百草谷奖励", 460, 220)]))
        .unwrap();
    assert!(matches!(waiting.kind, MoveKind::Wait));
}

#[test]
fn scratch_card_clicks_scratch_and_stops_after_result() {
    let mut task = DailyTask::new(DailyTaskKind::ScratchCard);
    let open = task
        .decide(&screen(
            "WELFARE",
            &[("每日福利", 420, 180), ("刮刮乐", 500, 250)],
        ))
        .unwrap();
    assert_eq!(open.name, "打开每日福利");

    let scratch = task
        .decide(&screen("CARD", &[("刮刮乐", 420, 180), ("刮奖", 500, 480)]))
        .unwrap();
    assert_eq!(scratch.name, "刮刮乐");
    assert!(matches!(scratch.kind, MoveKind::Tap));

    let result = task
        .decide(&screen(
            "CARD",
            &[("刮刮乐", 420, 180), ("刮奖成功", 500, 280)],
        ))
        .unwrap();
    assert!(matches!(result.kind, MoveKind::Finish));
}

#[test]
fn every_kind_fails_on_payment_trade_or_team_destruction_words() {
    for kind in [
        DailyTaskKind::ActiveRewards,
        DailyTaskKind::GuildSignIn,
        DailyTaskKind::TriviaAppreciation,
        DailyTaskKind::BaicaoValley,
        DailyTaskKind::ScratchCard,
    ] {
        for word in ["支付", "交易", "退出队伍", "解散队伍"] {
            let mut task = DailyTask::new(kind);
            let move_ = task.decide(&screen("OTHER", &[(word, 400, 300)])).unwrap();
            assert!(matches!(move_.kind, MoveKind::Fail), "{kind:?} {word}");
        }
    }
}
