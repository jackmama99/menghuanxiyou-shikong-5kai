use std::env;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use wuji30_rust::ai::{validate_decision, AiAction, AiDecision, CommandPlanner};
use wuji30_rust::coordinator::{FiveSlotSupervisor, SlotEvent, SLOT_COUNT};
use wuji30_rust::daily_tasks::{DailyTask, DailyTaskKind};
use wuji30_rust::dungeon_tasks::{DungeonTask, DungeonTaskKind};
use wuji30_rust::engine::{SlotRunner, Task};
use wuji30_rust::ghost_escort::{EscortTask, GhostTask};
use wuji30_rust::journal::{JsonlJournal, SlotReceipt};
use wuji30_rust::layout::{Rect, TileLayout};
use wuji30_rust::native::{arrange_game_windows, find_game_windows};
use wuji30_rust::native_tasks::{NativeTask, NativeTaskKind};
use wuji30_rust::party_tasks::PartyTask;
use wuji30_rust::single_tasks::{SingleTask, SingleTaskKind};
use wuji30_rust::slot_io::NativeSlotIo;
use wuji30_rust::tasks::{AiTask, ShimenTask};

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
unsafe extern "system" fn console_handler(signal: u32) -> i32 {
    if signal == 0 || signal == 2 {
        STOP_REQUESTED.store(true, Ordering::Release);
        1
    } else {
        0
    }
}

#[cfg(windows)]
fn install_console_handler() {
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetConsoleCtrlHandler(
                handler: Option<unsafe extern "system" fn(u32) -> i32>,
                add: i32,
            ) -> i32;
        }
        let _ = SetConsoleCtrlHandler(Some(console_handler), 1);
    }
}

#[cfg(not(windows))]
fn install_console_handler() {}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("无极 3.0 Rust AI 版 0.1.0");
        return;
    }
    if args.iter().any(|arg| arg == "--self-test") {
        let layout = TileLayout::two_plus_three(Rect::new(0, 0, 2560, 1392));
        assert!(TileLayout::fits(
            Rect::new(0, 0, 2560, 1392),
            layout.as_ref()
        ));
        let decision = AiDecision {
            action: AiAction::Wait {
                ms: 300,
                note: "自检".into(),
            },
            reason: "安全动作".into(),
            confidence: 1.0,
        };
        validate_decision(&decision).expect("AI 安全层自检失败");
        println!("Rust AI 核心自检通过");
        return;
    }
    if args.iter().any(|arg| arg == "--list-windows") {
        let windows = find_game_windows();
        println!("发现 {} 个游戏窗口", windows.len());
        for (index, window) in windows.iter().enumerate() {
            println!(
                "{}号 hwnd={} pid={} 标题={}",
                index + 1,
                window.hwnd,
                window.pid,
                window.title
            );
        }
        return;
    }
    if let Some(position) = args.iter().position(|arg| arg == "--arrange-five") {
        let width = args
            .get(position + 1)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(2560);
        let height = args
            .get(position + 2)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(1392);
        match arrange_game_windows(Rect::new(0, 0, width, height)) {
            Ok(windows) => println!("已按 2+3 排布 {} 个游戏窗口", windows.len().min(SLOT_COUNT)),
            Err(error) => eprintln!("五开排布未执行：{error}"),
        }
        return;
    }
    if let Some(position) = args.iter().position(|arg| arg == "--run-ai") {
        let goal = args
            .get(position + 1)
            .cloned()
            .unwrap_or_else(|| "按当前日程完成单人任务".into());
        run_ai_one(goal, &args);
        return;
    }
    if let Some(position) = args.iter().position(|arg| arg == "--run-five-ai") {
        let goal = args
            .get(position + 1)
            .cloned()
            .unwrap_or_else(|| "按当前日程完成单人任务".into());
        run_ai_five(goal, &args);
        return;
    }
    if args.is_empty() {
        wuji30_rust::gui::run();
        return;
    }
    println!("无极 3.0 Rust AI 版核心已就绪");
    println!("使用 --self-test 检查核心，--list-windows 枚举窗口，--arrange-five 宽 高 排布窗口，--run-ai 任务名启动一路 AI，--run-five-ai 任务名启动五路 AI");
}

fn reader_and_planner(args: &[String]) -> (PathBuf, String, Option<String>) {
    let reader_dir = args
        .iter()
        .position(|arg| arg == "--reader")
        .and_then(|index| args.get(index + 1))
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|base| wuji30_rust::reader::ReaderClient::default_directory(&base))
        })
        .unwrap_or_else(|| PathBuf::from("Reader/_internal"));
    let ai_program = args
        .iter()
        .position(|arg| arg == "--ai-command")
        .and_then(|index| args.get(index + 1))
        .cloned()
        .or_else(|| std::env::var("WUJI30_AI_COMMAND").ok())
        .unwrap_or_else(|| "ai_adapter_example.py".into());
    let ai_args = args
        .iter()
        .position(|arg| arg == "--ai-arg")
        .and_then(|index| args.get(index + 1))
        .cloned();
    (reader_dir, ai_program, ai_args)
}

fn make_planner(
    reader_dir: &PathBuf,
    ai_program: &str,
    ai_args: &Option<String>,
) -> CommandPlanner {
    let mut planner = if ai_program.to_ascii_lowercase().ends_with(".py") {
        let python = reader_dir.join("python.exe");
        CommandPlanner::new(python).arg(ai_program.to_owned())
    } else {
        CommandPlanner::new(ai_program.to_owned())
    };
    if let Some(value) = ai_args.clone() {
        planner = planner.arg(value);
    }
    planner
}

fn make_task(
    goal: &str,
    slot: usize,
    reader_dir: &PathBuf,
    ai_program: &str,
    ai_args: &Option<String>,
    force_ai: bool,
) -> Box<dyn Task> {
    if !force_ai && goal.contains("师门") {
        return Box::new(ShimenTask::default());
    }
    if !force_ai && (goal.contains("捉鬼") || goal.contains("抓鬼")) {
        return Box::new(GhostTask::new());
    }
    if !force_ai && (goal.contains("运镖") || goal.contains("押镖")) {
        return Box::new(EscortTask::new());
    }
    if !force_ai && goal.contains("秘境") {
        return Box::new(DungeonTask::new(DungeonTaskKind::Tower));
    }
    if !force_ai && (goal.contains("副本") || goal.contains("挑战")) {
        return Box::new(DungeonTask::new(DungeonTaskKind::Ordinary));
    }
    if !force_ai
        && (goal.contains("退出队伍") || goal.contains("退队") || goal.contains("队伍释放"))
    {
        return Box::new(PartyTask::new());
    }
    if !force_ai {
        if let Ok(kind) = goal.parse::<NativeTaskKind>() {
            return Box::new(NativeTask::new(kind));
        }
        if let Ok(kind) = goal.parse::<SingleTaskKind>() {
            if matches!(kind, SingleTaskKind::TreasureMap) {
                return Box::new(SingleTask::new(kind));
            }
        }
        if let Ok(kind) = goal.parse::<DailyTaskKind>() {
            return Box::new(DailyTask::new(kind));
        }
    }
    Box::new(AiTask::new(
        make_planner(reader_dir, ai_program, ai_args),
        slot,
        goal.to_owned(),
    ))
}

fn write_journal(slot: usize, action: &str, result: &str) {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let path = base.join("Wuji30").join("run.jsonl");
    if let Ok(receipt) = SlotReceipt::new(slot, action, result, None::<&str>) {
        let _ = JsonlJournal::new(path).append_receipt(&receipt);
    }
}

fn run_ai_one(goal: String, args: &[String]) {
    STOP_REQUESTED.store(false, Ordering::Release);
    install_console_handler();
    let windows = find_game_windows();
    if windows.is_empty() {
        eprintln!("没有发现游戏窗口，一路 AI 暂不启动。先打开一个游戏窗口，再重试。");
        return;
    }
    let slot = args
        .iter()
        .position(|arg| arg == "--slot")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1)
        .saturating_sub(1);
    let slot = slot.min(windows.len() - 1);
    let (reader_dir, ai_program, ai_args) = reader_and_planner(args);
    let mut io = NativeSlotIo::new(windows[slot].clone(), reader_dir.clone());
    let mut runner = SlotRunner {
        log: Box::new(|line| println!("一路 {}", line)),
        ..Default::default()
    };
    let mut task: Box<dyn Task> = if args.iter().any(|arg| arg == "--ai-only") {
        Box::new(AiTask::new(
            make_planner(&reader_dir, &ai_program, &ai_args),
            slot + 1,
            goal.clone(),
        ))
    } else {
        make_task(&goal, slot + 1, &reader_dir, &ai_program, &ai_args, false)
    };
    let task_name = task.name().to_owned();
    let result = runner.run(
        &mut io,
        &mut *task,
        &|| STOP_REQUESTED.load(Ordering::Acquire),
        600,
    );
    write_journal(slot, &task_name, &result.to_string());
    println!("{}号 {}", slot + 1, result);
}

fn run_ai_five(goal: String, args: &[String]) {
    STOP_REQUESTED.store(false, Ordering::Release);
    install_console_handler();
    let windows = find_game_windows();
    if windows.len() < SLOT_COUNT {
        eprintln!(
            "只发现 {} 个游戏窗口，需要 5 个窗口才启动五路 AI。",
            windows.len()
        );
        return;
    }
    let (reader_dir, ai_program, ai_args) = reader_and_planner(args);
    let supervisor = FiveSlotSupervisor::start({
        let windows = windows.clone();
        let reader_dir = reader_dir.clone();
        move |slot| Box::new(NativeSlotIo::new(windows[slot].clone(), reader_dir.clone()))
    });
    let mut expected = 0usize;
    for slot in 0..SLOT_COUNT {
        let task = make_task(
            &goal,
            slot + 1,
            &reader_dir,
            &ai_program,
            &ai_args,
            args.iter().any(|arg| arg == "--ai-only"),
        );
        match supervisor.run(slot, task) {
            Ok(()) => expected += 1,
            Err(error) => eprintln!("{}号启动失败：{}", slot + 1, error),
        }
    }
    let mut finished = 0usize;
    let mut task_names = vec![String::new(); SLOT_COUNT];
    while finished < expected {
        if STOP_REQUESTED.load(Ordering::Acquire) {
            supervisor.stop_all();
        }
        std::thread::sleep(Duration::from_millis(200));
        for event in supervisor.drain_events() {
            match event {
                SlotEvent::Started { slot, task } => {
                    task_names[slot] = task.clone();
                    println!("{}号开始 {}", slot + 1, task)
                }
                SlotEvent::Log { slot, line } => println!("{}号 {}", slot + 1, line),
                SlotEvent::Finished { slot, result } => {
                    write_journal(slot, &task_names[slot], &result.to_string());
                    println!("{}号 {}", slot + 1, result);
                    finished += 1;
                }
                SlotEvent::Exited { .. } => {}
            }
        }
    }
    supervisor.shutdown();
}
