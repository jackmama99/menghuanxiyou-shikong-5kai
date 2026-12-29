// Keep this focused integration test self contained until the application
// chooses where to export the new module from lib.rs.
#[path = "../src/dungeon_tasks.rs"]
mod dungeon_tasks;
#[path = "../src/engine.rs"]
mod engine;
#[path = "../src/screen.rs"]
mod screen;

use dungeon_tasks::{DungeonTask, DungeonTaskKind};
use engine::{MoveKind, Task};
use screen::{Screen, Word};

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
fn tower_clicks_explicit_start_then_waits_for_combat_and_finishes_on_settlement() {
    let mut task = DungeonTask::tower();
    let start = frame(
        "MAP",
        &[
            ("秘境降妖", 450, 100),
            ("挑战次数 1/1", 450, 145),
            ("开始挑战", 760, 520),
        ],
    );
    let action = task.decide(&start).unwrap();
    assert_eq!(action.name, "开始挑战");
    assert!(matches!(action.kind, MoveKind::Tap));

    let repeated = task.decide(&start).unwrap();
    assert!(matches!(repeated.kind, MoveKind::Wait));
    let fight = task
        .decide(&frame("FIGHT", &[("自动战斗", 760, 560)]))
        .unwrap();
    assert!(matches!(fight.kind, MoveKind::Wait));

    let done = frame(
        "OTHER",
        &[
            ("秘境通关", 450, 180),
            ("副本评分", 450, 230),
            ("奖励", 450, 280),
        ],
    );
    let finished = task.decide(&done).unwrap();
    assert!(matches!(finished.kind, MoveKind::Finish));
}

#[test]
fn ordinary_dungeon_accepts_only_exact_progress_buttons() {
    let mut task = DungeonTask::new(DungeonTaskKind::Ordinary);
    let enter = task
        .decide(&frame(
            "MAP",
            &[("普通副本", 450, 100), ("进入副本", 760, 520)],
        ))
        .unwrap();
    assert_eq!(enter.name, "进入副本");

    let next = frame(
        "MAP",
        &[
            ("副本", 450, 100),
            ("第2关", 760, 180),
            ("下一关", 760, 520),
        ],
    );
    let action = task.decide(&next).unwrap();
    assert_eq!(action.name, "下一关");
    assert_eq!(task.stage(), Some(2));
}

#[test]
fn high_level_and_paid_surfaces_fail_closed() {
    for words in [
        vec![("高级副本", 450, 100), ("开始挑战", 760, 520)],
        vec![
            ("秘境降妖", 450, 100),
            ("支付仙玉", 450, 230),
            ("开始挑战", 760, 520),
        ],
    ] {
        let mut task = DungeonTask::tower();
        let result = task.decide(&frame("MAP", &words)).unwrap();
        assert!(matches!(result.kind, MoveKind::Fail));
    }
}

#[test]
fn team_destructive_operations_fail_but_plain_party_label_is_not_a_click() {
    let mut task = DungeonTask::tower();
    let result = task
        .decide(&frame(
            "MAP",
            &[
                ("秘境降妖", 450, 100),
                ("队伍", 300, 80),
                ("退出队伍", 500, 350),
            ],
        ))
        .unwrap();
    assert!(matches!(result.kind, MoveKind::Fail));

    let waiting = task
        .decide(&frame("MAP", &[("秘境降妖", 450, 100), ("队伍", 300, 80)]))
        .unwrap();
    assert!(matches!(waiting.kind, MoveKind::Wait));
}

#[test]
fn unclear_skill_selection_is_rejected() {
    let mut task = DungeonTask::ordinary();
    let result = task
        .decide(&frame(
            "OTHER",
            &[
                ("普通副本", 450, 100),
                ("请选择技能", 450, 300),
                ("开始挑战", 760, 520),
            ],
        ))
        .unwrap();
    assert!(matches!(result.kind, MoveKind::Fail));
}

#[test]
fn conflicting_attempt_counts_are_rejected_before_clicking() {
    let mut task = DungeonTask::tower();
    let result = task
        .decide(&frame(
            "MAP",
            &[
                ("秘境降妖", 450, 100),
                ("挑战次数 1/3", 450, 145),
                ("剩余挑战次数 2/3", 450, 175),
                ("开始挑战", 760, 520),
            ],
        ))
        .unwrap();
    assert!(matches!(result.kind, MoveKind::Fail));
}

#[test]
fn multiple_progress_buttons_and_unproven_completion_are_not_guessed() {
    let mut task = DungeonTask::tower();
    let ambiguous = task
        .decide(&frame(
            "MAP",
            &[
                ("秘境降妖", 450, 100),
                ("开始挑战", 700, 520),
                ("自动挑战", 820, 520),
            ],
        ))
        .unwrap();
    assert!(matches!(ambiguous.kind, MoveKind::Fail));

    let mut task = DungeonTask::tower();
    let entry = frame("MAP", &[("秘境降妖", 450, 100), ("开始挑战", 760, 520)]);
    task.decide(&entry);
    let unproven = task
        .decide(&frame("OTHER", &[("奖励", 450, 230), ("返回", 760, 520)]))
        .unwrap();
    assert!(matches!(unproven.kind, MoveKind::Wait));
}
