use wuji30_rust::engine::{MoveKind, Task};
use wuji30_rust::ghost_escort::{EscortTask, GhostTask};
use wuji30_rust::screen::{Screen, Word};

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
fn ghost_round_state_machine_is_offline_and_bounded() {
    let mut task = GhostTask::new();
    assert_eq!(
        task.decide(&frame(
            "LIST",
            &[("捉鬼任务", 320, 220), ("参加", 650, 220)]
        ))
        .unwrap()
        .name,
        "参加"
    );
    assert_eq!(
        task.decide(&frame("MASTER", &[("领捉鬼", 540, 400)]))
            .unwrap()
            .name,
        "领捉鬼"
    );
    assert_eq!(
        task.decide(&frame("MAP", &[("捉鬼(1/10)", 772, 154)]))
            .unwrap()
            .name,
        "点捉鬼"
    );
    let waiting = task
        .decide(&frame("FIGHT", &[("自动战斗", 450, 500)]))
        .unwrap();
    assert!(matches!(waiting.kind, MoveKind::Wait));
    assert!(matches!(
        task.decide(&frame("MAP", &[("捉鬼(10/10)", 772, 154)]))
            .unwrap()
            .kind,
        MoveKind::Wait
    ));
    let offer = frame(
        "OTHER",
        &[
            ("已捉完10只鬼，是否继续捉鬼?", 450, 320),
            ("确定", 543, 391),
            ("取消", 373, 391),
        ],
    );
    assert_eq!(task.decide(&offer).unwrap().name, "停捉鬼");
    assert!(matches!(
        task.decide(&frame("MAP", &[])).unwrap().kind,
        MoveKind::Finish
    ));
}

#[test]
fn ordinary_escort_safety_gate_never_confirms_deposit_or_high_level() {
    let mut task = EscortTask::with_goal(1);
    assert_eq!(
        task.decide(&frame(
            "LIST",
            &[
                ("运镖任务", 320, 220),
                ("次数0/3", 320, 266),
                ("参加", 650, 220)
            ]
        ))
        .unwrap()
        .name,
        "参加"
    );
    let menu = frame(
        "MAP",
        &[
            ("请选择要做的事", 710, 368),
            ("押送普通镖银", 761, 433),
            ("押送高级镖银(有难度)", 761, 485),
        ],
    );
    assert_eq!(task.decide(&menu).unwrap().name, "选普通镖");
    let deposit = task
        .decide(&frame(
            "OTHER",
            &[
                ("交付押金30000，押送1趟普通镖银?", 453, 323),
                ("取消", 373, 391),
                ("确定", 543, 391),
            ],
        ))
        .unwrap();
    assert!(matches!(deposit.kind, MoveKind::Fail));
    let mut high = EscortTask::new();
    let blocked = high
        .decide(&frame("MAP", &[("押送高级镖银(有难度)", 761, 485)]))
        .unwrap();
    assert!(matches!(blocked.kind, MoveKind::Fail));
}
