//! 五路任务调度器。
//!
//! 每个槽位独立线程、独立停止标记和独立 `SlotIo`。一个窗口超时或 Reader 出错时，
//! 只结束当前槽位，不会阻塞另外四路。

use crate::engine::{SlotIo, SlotRunner, Task, TaskResult};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

pub const SLOT_COUNT: usize = 5;

pub enum SlotCommand {
    Run(Box<dyn Task>),
    Stop,
    Shutdown,
}

#[derive(Debug)]
pub enum SlotEvent {
    Started { slot: usize, task: String },
    Log { slot: usize, line: String },
    Finished { slot: usize, result: TaskResult },
    Exited { slot: usize },
}

struct Worker {
    sender: Sender<SlotCommand>,
    stop: Arc<AtomicBool>,
    events: Receiver<SlotEvent>,
    join: Option<JoinHandle<()>>,
}

pub struct FiveSlotSupervisor {
    workers: Vec<Worker>,
}

impl FiveSlotSupervisor {
    pub fn start<F>(mut io_factory: F) -> Self
    where
        F: FnMut(usize) -> Box<dyn SlotIo> + Send + 'static,
    {
        let mut workers = Vec::with_capacity(SLOT_COUNT);
        for slot in 0..SLOT_COUNT {
            let (command_tx, command_rx) = mpsc::channel();
            let (event_tx, event_rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_for_thread = Arc::clone(&stop);
            let mut io = io_factory(slot);
            let join = thread::Builder::new()
                .name(format!("wuji-slot-{}", slot + 1))
                .spawn(move || {
                    while let Ok(command) = command_rx.recv() {
                        match command {
                            SlotCommand::Run(mut task) => {
                                stop_for_thread.store(false, Ordering::Release);
                                let task_name = task.name().to_owned();
                                let _ = event_tx.send(SlotEvent::Started {
                                    slot,
                                    task: task_name,
                                });
                                let event_log = event_tx.clone();
                                let mut runner = SlotRunner {
                                    log: Box::new(move |line| {
                                        let _ = event_log.send(SlotEvent::Log { slot, line });
                                    }),
                                    ..SlotRunner::default()
                                };
                                let stop_flag = Arc::clone(&stop_for_thread);
                                let result = runner.run(
                                    &mut *io,
                                    &mut *task,
                                    &|| stop_flag.load(Ordering::Acquire),
                                    600,
                                );
                                let _ = event_tx.send(SlotEvent::Finished { slot, result });
                            }
                            SlotCommand::Stop => stop_for_thread.store(true, Ordering::Release),
                            SlotCommand::Shutdown => break,
                        }
                    }
                    let _ = event_tx.send(SlotEvent::Exited { slot });
                })
                .expect("failed to create slot worker");
            workers.push(Worker {
                sender: command_tx,
                stop,
                events: event_rx,
                join: Some(join),
            });
        }
        Self { workers }
    }

    pub fn run(&self, slot: usize, task: Box<dyn Task>) -> Result<(), String> {
        let worker = self
            .workers
            .get(slot)
            .ok_or_else(|| format!("槽位 {} 不存在", slot + 1))?;
        worker
            .sender
            .send(SlotCommand::Run(task))
            .map_err(|_| "槽位线程已退出".into())
    }

    pub fn stop(&self, slot: usize) -> Result<(), String> {
        let worker = self
            .workers
            .get(slot)
            .ok_or_else(|| format!("槽位 {} 不存在", slot + 1))?;
        worker.stop.store(true, Ordering::Release);
        worker
            .sender
            .send(SlotCommand::Stop)
            .map_err(|_| "槽位线程已退出".into())
    }

    pub fn stop_all(&self) {
        for worker in &self.workers {
            worker.stop.store(true, Ordering::Release);
            let _ = worker.sender.send(SlotCommand::Stop);
        }
    }

    pub fn drain_events(&self) -> Vec<SlotEvent> {
        let mut events = Vec::new();
        for worker in &self.workers {
            loop {
                match worker.events.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
        }
        events
    }

    pub fn shutdown(mut self) {
        for worker in &self.workers {
            worker.stop.store(true, Ordering::Release);
            let _ = worker.sender.send(SlotCommand::Shutdown);
        }
        for worker in &mut self.workers {
            if let Some(join) = worker.join.take() {
                let _ = join.join();
            }
        }
    }
}

impl Drop for FiveSlotSupervisor {
    fn drop(&mut self) {
        for worker in &self.workers {
            worker.stop.store(true, Ordering::Release);
            let _ = worker.sender.send(SlotCommand::Shutdown);
        }
        for worker in &mut self.workers {
            if let Some(join) = worker.join.take() {
                let _ = join.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{IoError, SlotIo};
    use crate::screen::{Screen, Word};
    use crate::tasks::OpenActivityTask;

    struct FakeSlotIo {
        screen: Screen,
    }
    impl SlotIo for FakeSlotIo {
        fn available(&self) -> bool {
            true
        }
        fn availability_issue(&self) -> String {
            String::new()
        }
        fn observe(&mut self) -> Result<Option<Screen>, IoError> {
            Ok(Some(self.screen.clone()))
        }
        fn click(&mut self, _: i32, _: i32) -> Result<(), IoError> {
            self.screen = Screen {
                tag: "LIST".into(),
                words: vec![Word {
                    x: 470,
                    y: 140,
                    p: 960,
                    t: "日常活动".into(),
                }],
                ..Default::default()
            };
            Ok(())
        }
        fn shortcut(&mut self, _: u16, _: bool, _: bool, _: bool) -> Result<(), IoError> {
            Ok(())
        }
        fn sleep(&mut self, _: u64) {}
    }

    #[test]
    fn runs_five_slots_independently() {
        let supervisor = FiveSlotSupervisor::start(|_| {
            Box::new(FakeSlotIo {
                screen: Screen {
                    tag: "MAP".into(),
                    words: vec![Word {
                        x: 280,
                        y: 51,
                        p: 970,
                        t: "活动".into(),
                    }],
                    ..Default::default()
                },
            })
        });
        for slot in 0..SLOT_COUNT {
            supervisor.run(slot, Box::new(OpenActivityTask)).unwrap();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut finished = 0usize;
        while finished < SLOT_COUNT && std::time::Instant::now() < deadline {
            for event in supervisor.drain_events() {
                if let SlotEvent::Finished { result, .. } = event {
                    assert!(matches!(result, crate::engine::TaskResult::Finished(_)));
                    finished += 1;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(finished, SLOT_COUNT);
        supervisor.shutdown();
    }
}
