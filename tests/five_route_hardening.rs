//! Offline hardening checks for the five-slot supervisor.
//!
//! These tests deliberately use fake `SlotIo` implementations. They do not find,
//! inspect, or send input to a real game window. Passing these checks proves only
//! the local supervisor/runner coordination, not five-window business behavior.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use wuji30_rust::coordinator::{FiveSlotSupervisor, SlotEvent, SLOT_COUNT};
use wuji30_rust::engine::{IoError, Move, SlotIo, Task, TaskResult};
use wuji30_rust::Screen;

struct ScriptIo {
    available: bool,
    issue: &'static str,
    screen: Screen,
    _drop_probe: Option<DropProbe>,
    slow_sleep: bool,
}

struct DropProbe(Arc<AtomicUsize>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl ScriptIo {
    fn healthy() -> Self {
        Self {
            available: true,
            issue: "",
            screen: Screen::default(),
            _drop_probe: None,
            slow_sleep: false,
        }
    }

    fn unavailable(issue: &'static str) -> Self {
        Self {
            available: false,
            issue,
            ..Self::healthy()
        }
    }

    fn with_drop_counter(counter: Arc<AtomicUsize>) -> Self {
        Self {
            _drop_probe: Some(DropProbe(counter)),
            ..Self::healthy()
        }
    }
}

impl SlotIo for ScriptIo {
    fn available(&self) -> bool {
        self.available
    }

    fn availability_issue(&self) -> String {
        self.issue.to_owned()
    }

    fn observe(&mut self) -> Result<Option<Screen>, IoError> {
        Ok(Some(self.screen.clone()))
    }

    fn click(&mut self, _x: i32, _y: i32) -> Result<(), IoError> {
        Ok(())
    }

    fn shortcut(
        &mut self,
        _key: u16,
        _alt: bool,
        _ctrl: bool,
        _shift: bool,
    ) -> Result<(), IoError> {
        Ok(())
    }

    fn sleep(&mut self, _ms: u64) {
        if self.slow_sleep {
            // Keep the active-task test cooperative while still exercising the
            // real runner loop and its stop flag.
            thread::sleep(Duration::from_millis(1));
        }
    }
}

struct FinishTask {
    name: String,
    emitted: bool,
}

impl FinishTask {
    fn new(slot: usize) -> Self {
        Self {
            name: format!("offline-finish-{slot}"),
            emitted: false,
        }
    }
}

impl Task for FinishTask {
    fn name(&self) -> &str {
        &self.name
    }

    fn decide(&mut self, _screen: &Screen) -> Option<Move> {
        if self.emitted {
            None
        } else {
            self.emitted = true;
            Some(Move::finish("offline complete"))
        }
    }
}

struct WaitingTask;

impl Task for WaitingTask {
    fn name(&self) -> &str {
        "offline-wait"
    }

    fn decide(&mut self, _screen: &Screen) -> Option<Move> {
        // `SlotRunner` will repeatedly sleep and re-check the shared stop flag.
        None
    }
}

fn collect_until<F>(supervisor: &FiveSlotSupervisor, done: F) -> Vec<SlotEvent>
where
    F: Fn(&[SlotEvent]) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut events = Vec::new();
    while Instant::now() < deadline {
        events.extend(supervisor.drain_events());
        if done(&events) {
            return events;
        }
        thread::sleep(Duration::from_millis(2));
    }
    events.extend(supervisor.drain_events());
    events
}

#[test]
fn five_slots_emit_started_and_finished_events_without_cross_talk() {
    let supervisor = FiveSlotSupervisor::start(|_| Box::new(ScriptIo::healthy()));
    for slot in 0..SLOT_COUNT {
        supervisor
            .run(slot, Box::new(FinishTask::new(slot)))
            .expect("offline slot should accept a task");
    }

    let events = collect_until(&supervisor, |events| {
        events
            .iter()
            .filter(|event| matches!(event, SlotEvent::Finished { .. }))
            .count()
            == SLOT_COUNT
    });

    let mut started = [false; SLOT_COUNT];
    let mut finished = [false; SLOT_COUNT];
    for event in &events {
        match event {
            SlotEvent::Started { slot, task } => {
                assert!(*slot < SLOT_COUNT);
                assert!(task.starts_with("offline-finish-"));
                started[*slot] = true;
            }
            SlotEvent::Finished { slot, result } => {
                assert!(*slot < SLOT_COUNT);
                assert_eq!(result, &TaskResult::Finished("offline complete".into()));
                finished[*slot] = true;
            }
            SlotEvent::Log { .. } | SlotEvent::Exited { .. } => {}
        }
    }
    assert!(started.into_iter().all(|seen| seen));
    assert!(finished.into_iter().all(|seen| seen));
    supervisor.shutdown();
}

#[test]
fn one_unavailable_slot_isolated_from_the_other_four() {
    let supervisor = FiveSlotSupervisor::start(|slot| {
        if slot == 2 {
            Box::new(ScriptIo::unavailable("slot 3 offline"))
        } else {
            Box::new(ScriptIo::healthy())
        }
    });
    for slot in 0..SLOT_COUNT {
        supervisor
            .run(slot, Box::new(FinishTask::new(slot)))
            .expect("all five command channels should be live");
    }

    let events = collect_until(&supervisor, |events| {
        events
            .iter()
            .filter(|event| matches!(event, SlotEvent::Finished { .. }))
            .count()
            == SLOT_COUNT
    });
    let mut results = vec![None; SLOT_COUNT];
    for event in events {
        if let SlotEvent::Finished { slot, result } = event {
            results[slot] = Some(result);
        }
    }
    assert!(
        matches!(results[2], Some(TaskResult::Unverified(ref reason)) if reason == "slot 3 offline")
    );
    for slot in [0, 1, 3, 4] {
        assert_eq!(
            results[slot],
            Some(TaskResult::Finished("offline complete".into()))
        );
    }
    supervisor.shutdown();
}

#[test]
fn stop_all_stops_each_active_slot_and_keeps_results_independent() {
    let supervisor = FiveSlotSupervisor::start(|_| {
        Box::new(ScriptIo {
            slow_sleep: true,
            ..ScriptIo::healthy()
        })
    });
    for slot in 0..SLOT_COUNT {
        supervisor
            .run(slot, Box::new(WaitingTask))
            .expect("active slot should accept a task");
    }
    let _started = collect_until(&supervisor, |events| {
        events
            .iter()
            .filter(|event| matches!(event, SlotEvent::Started { .. }))
            .count()
            == SLOT_COUNT
    });

    supervisor.stop_all();
    let events = collect_until(&supervisor, |events| {
        events
            .iter()
            .filter(|event| matches!(event, SlotEvent::Finished { .. }))
            .count()
            == SLOT_COUNT
    });
    let stopped: Vec<_> = events
        .into_iter()
        .filter_map(|event| match event {
            SlotEvent::Finished { slot, result } => Some((slot, result)),
            _ => None,
        })
        .collect();
    assert_eq!(stopped.len(), SLOT_COUNT);
    for (slot, result) in stopped {
        assert!(slot < SLOT_COUNT);
        assert_eq!(result, TaskResult::Stopped);
    }
    supervisor.shutdown();
}

#[test]
fn shutdown_of_idle_workers_returns_promptly() {
    let started = Instant::now();
    let supervisor = FiveSlotSupervisor::start(|_| Box::new(ScriptIo::healthy()));
    supervisor.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "idle shutdown took {:?}",
        started.elapsed()
    );
}

#[test]
fn drop_joins_idle_workers_and_releases_each_fake_io() {
    let dropped = Arc::new(AtomicUsize::new(0));
    {
        let dropped_for_factory = Arc::clone(&dropped);
        let supervisor = FiveSlotSupervisor::start(move |_| {
            Box::new(ScriptIo::with_drop_counter(Arc::clone(
                &dropped_for_factory,
            )))
        });
        // Exercise the Drop implementation directly, without touching a native
        // window or relying on a process-global side effect.
        drop(supervisor);
    }
    assert_eq!(dropped.load(Ordering::SeqCst), SLOT_COUNT);
}

// The supervisor sets each atomic stop flag before shutdown and Drop. The
// active-work test still calls stop_all first so it also verifies the public
// stop path and keeps this offline test deterministic.
