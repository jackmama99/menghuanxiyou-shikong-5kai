mod engine {
    pub use wuji30_rust::engine::{Move, MoveKind, Task};
}
mod screen {
    pub use wuji30_rust::screen::{Screen, Word};
}

#[path = "../src/party_tasks.rs"]
mod party_tasks;

use engine::MoveKind;
use party_tasks::{observe_party, PartyStatus, PartyTask};
use screen::{Screen, Word};

fn frame(words: &[(&str, i32, i32)]) -> Screen {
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
fn public_observer_is_read_only() {
    let observed = observe_party(&frame(&[("队伍列表", 450, 180)]));
    assert_eq!(observed.status, PartyStatus::TeamList);
    assert!(!observed.is_solo());
}

#[test]
fn public_task_requires_stable_exit_evidence() {
    let mut task = PartyTask::new();
    let roster = frame(&[("退出队伍", 125, 559)]);
    assert!(matches!(task.decide(&roster).unwrap().kind, MoveKind::Wait));
    assert_eq!(task.decide(&roster).unwrap().name, "退出队伍");
}

#[test]
fn public_task_finishes_on_solo_map_receipt() {
    let mut task = PartyTask::new();
    let solo = frame(&[("单人地图", 450, 180)]);
    assert!(matches!(task.decide(&solo).unwrap().kind, MoveKind::Wait));
    assert!(matches!(task.decide(&solo).unwrap().kind, MoveKind::Finish));
}

#[test]
fn public_task_fails_on_invite_kick_transfer_trade_or_payment() {
    for word in ["邀请", "踢人", "队长转让", "交易", "支付"] {
        let mut task = PartyTask::new();
        let move_ = task.decide(&frame(&[(word, 400, 300)])).unwrap();
        assert!(matches!(move_.kind, MoveKind::Fail), "{word}");
    }
}

#[test]
fn public_task_waits_on_conflicting_team_controls() {
    let mut task = PartyTask::new();
    let frame = frame(&[("创建队伍", 125, 559), ("退出队伍", 125, 559)]);
    assert!(matches!(task.decide(&frame).unwrap().kind, MoveKind::Wait));
}

#[test]
fn public_task_finishes_after_stable_create_team_button() {
    let mut task = PartyTask::new();
    let solo = frame(&[("创建队伍", 125, 559)]);
    assert!(matches!(task.decide(&solo).unwrap().kind, MoveKind::Wait));
    assert!(matches!(task.decide(&solo).unwrap().kind, MoveKind::Finish));
}
