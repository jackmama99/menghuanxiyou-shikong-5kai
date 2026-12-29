#[path = "../src/engine.rs"]
mod engine;
#[path = "../src/native_tasks.rs"]
mod native_tasks;
#[path = "../src/screen.rs"]
mod screen;

use engine::{MoveKind, Task};
use native_tasks::{MgPanel27, NativeRuns, NativeTask, NativeTaskKind};
use screen::{Screen, Word};
use std::str::FromStr;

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
fn native_catalog_matches_safe_entries() {
    assert!(NativeRuns::is_supported("帮派任务"));
    assert_eq!(
        NativeRuns::from_name("捉鬼").unwrap(),
        NativeTaskKind::GhostTask
    );
    assert_eq!(NativeRuns::page(NativeTaskKind::GuildSignIn), 1);
    assert_eq!(NativeRuns::page(NativeTaskKind::MistTower), 2);
    assert_eq!(NativeRuns::names(), MgPanel27::safe_entries());
}

#[test]
fn welfare_sign_in_taps_only_explicit_sign_button() {
    let mut task = NativeTask::new(NativeTaskKind::WelfareSignIn);
    let movement = task
        .decide(&frame("WELFARE", &[("福利", 200, 100), ("签到", 360, 180)]))
        .unwrap();
    assert_eq!(movement.kind, MoveKind::Tap);
    assert_eq!(movement.name, "福利签到");
}

#[test]
fn welfare_claim_surface_fails_closed() {
    let mut task = NativeTask::new(NativeTaskKind::WelfareSignIn);
    let movement = task
        .decide(&frame("WELFARE", &[("福利", 200, 100), ("领取", 360, 180)]))
        .unwrap();
    assert_eq!(movement.kind, MoveKind::Fail);
}

#[test]
fn guild_sign_in_waits_after_click_and_finishes_on_receipt() {
    let mut task = NativeTask::new(NativeTaskKind::GuildSignIn);
    let click = task
        .decide(&frame(
            "GUILD",
            &[("帮派福利", 220, 100), ("签到", 360, 180)],
        ))
        .unwrap();
    assert_eq!(click.kind, MoveKind::Tap);
    let waiting = task
        .decide(&frame(
            "GUILD",
            &[("帮派福利", 220, 100), ("签到", 360, 180)],
        ))
        .unwrap();
    assert_eq!(waiting.kind, MoveKind::Wait);
    let done = task
        .decide(&frame(
            "GUILD",
            &[("帮派福利", 220, 100), ("签到成功", 360, 180)],
        ))
        .unwrap();
    assert_eq!(done.kind, MoveKind::Finish);
}

#[test]
fn guild_mission_clicks_nearby_participate_entry() {
    let mut task = NativeTask::new(NativeTaskKind::GuildMission);
    let movement = task
        .decide(&frame(
            "ACTIVITY",
            &[("帮派任务", 240, 160), ("参加", 370, 164)],
        ))
        .unwrap();
    assert_eq!(movement.kind, MoveKind::Tap);
    assert_eq!(movement.name, "帮派任务");
}

#[test]
fn recognized_activity_waits_after_participate() {
    let mut task = NativeTask::new(NativeTaskKind::MistTower);
    let movement = task
        .decide(&frame("LIST", &[("迷魂塔", 240, 160), ("参加", 370, 164)]))
        .unwrap();
    assert_eq!(movement.kind, MoveKind::Tap);
    let waiting = task
        .decide(&frame("LIST", &[("迷魂塔", 240, 160), ("参加", 370, 164)]))
        .unwrap();
    assert_eq!(waiting.kind, MoveKind::Wait);
}

#[test]
fn unknown_activity_fails_closed() {
    let mut task = NativeTask::new(NativeTaskKind::GuildMission);
    let movement = task
        .decide(&frame(
            "ACTIVITY",
            &[("限时新活动", 240, 160), ("参加", 370, 164)],
        ))
        .unwrap();
    assert_eq!(movement.kind, MoveKind::Fail);
}

#[test]
fn blocked_actions_fail_for_every_native_task() {
    for kind in NativeTaskKind::ALL {
        let mut task = NativeTask::new(*kind);
        let movement = task
            .decide(&frame("ACTIVITY", &[("充值", 240, 160)]))
            .unwrap();
        assert_eq!(movement.kind, MoveKind::Fail, "{}", kind.label());
    }
}

#[test]
fn map_opens_activity_panel_without_guessing_task() {
    let mut task = NativeTask::new(NativeTaskKind::BaicaoValley);
    let movement = task.decide(&frame("MAP", &[("活动", 200, 120)])).unwrap();
    assert_eq!(movement.kind, MoveKind::Tap);
    assert_eq!(movement.name, "打开活动列表");
}

#[test]
fn unknown_name_is_rejected() {
    assert!(NativeTaskKind::from_str("未识别活动").is_err());
}
