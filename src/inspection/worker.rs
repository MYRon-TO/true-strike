//! Dedicated single-task boundary for synchronous inspection execution.
#![allow(
    dead_code,
    reason = "the production Worker composition is consumed through the later App Controller stage"
)]
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use tokio::sync::{mpsc, watch};

use crate::domain::id::InspectionId;
use crate::inspection::core::inspect;
use crate::inspection::message::{ExecuteInspection, InspectionWorkerClosed, WorkerOutcome};
use crate::inspection::result::InspectionCoreOutcome;

const WORKER_THREAD_NAME: &str = "inspection-worker";
const TASK_QUEUE_CAPACITY: usize = 1;

pub(crate) type CoreRunner =
    dyn Fn(&ExecuteInspection) -> InspectionCoreOutcome + Send + Sync + 'static;
type WorkerOutputSink = dyn Fn(WorkerOutputEnvelope) + Send + Sync + 'static;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkerPhase {
    Idle,
    Running(InspectionId),
    OutcomePending(InspectionId),
    Closing,
    Closed,
    Fatal,
}

struct Shared {
    phase: WorkerPhase,
    command_tx: Option<std::sync::mpsc::SyncSender<WorkerCommand>>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkerCloseCompletion {
    Pending,
    Closed,
    Fatal,
}

struct WorkerInner {
    shared: Mutex<Shared>,
    completion: watch::Sender<WorkerCloseCompletion>,
}

/// An internal protocol failure. Callers must treat this as fatal and panic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerProtocolError {
    NotIdle,
    ClosingOrClosed,
    WrongReceipt,
    DuplicateReceipt,
    CommandChannelClosed,
}

impl fmt::Display for WorkerProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "inspection worker protocol error: {self:?}")
    }
}

/// Receipt proving that the Actor has processed and released one output.
#[derive(Clone)]
pub(crate) struct WorkerOutcomeReceipt {
    inspection_id: InspectionId,
    worker: Arc<WorkerInner>,
}

impl fmt::Debug for WorkerOutcomeReceipt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WorkerOutcomeReceipt")
            .field("inspection_id", &self.inspection_id)
            .finish_non_exhaustive()
    }
}

impl WorkerOutcomeReceipt {
    pub(crate) fn acknowledge(self) -> Result<(), WorkerProtocolError> {
        let mut shared = self.worker.shared.lock().unwrap();
        match shared.phase {
            WorkerPhase::OutcomePending(id) if id == self.inspection_id => {
                shared.phase = WorkerPhase::Idle;
                Ok(())
            }
            WorkerPhase::OutcomePending(_) => Err(WorkerProtocolError::WrongReceipt),
            WorkerPhase::Idle => Err(WorkerProtocolError::DuplicateReceipt),
            WorkerPhase::Running(_)
            | WorkerPhase::Closing
            | WorkerPhase::Closed
            | WorkerPhase::Fatal => Err(WorkerProtocolError::WrongReceipt),
        }
    }
}

/// Reliable terminal output plus its processing receipt.
#[derive(Debug)]
pub(crate) struct WorkerOutputEnvelope {
    pub outcome: WorkerOutcome,
    pub receipt: WorkerOutcomeReceipt,
}

enum WorkerCommand {
    Execute(ExecuteInspection),
    Close,
}

/// Handle to the dedicated Inspection Worker.
#[derive(Clone)]
pub struct InspectionWorker {
    inner: Arc<WorkerInner>,
}

impl InspectionWorker {
    pub(crate) fn spawn(output_tx: mpsc::UnboundedSender<WorkerOutputEnvelope>) -> Self {
        Self::spawn_with_sink(Arc::new(move |output| {
            output_tx
                .send(output)
                .expect("inspection worker outcome receiver unexpectedly closed");
        }))
    }

    pub(crate) fn spawn_with_sink(output_sink: Arc<WorkerOutputSink>) -> Self {
        Self::spawn_with_runner_and_sink(
            output_sink,
            Arc::new(|task| inspect(&task.frame, &task.plan, &task.cancellation)),
        )
    }

    pub(crate) fn spawn_with_runner(
        output_tx: mpsc::UnboundedSender<WorkerOutputEnvelope>,
        runner: Arc<CoreRunner>,
    ) -> Self {
        Self::spawn_with_runner_and_sink(
            Arc::new(move |output| {
                output_tx
                    .send(output)
                    .expect("inspection worker outcome receiver unexpectedly closed");
            }),
            runner,
        )
    }

    fn spawn_with_runner_and_sink(
        output_sink: Arc<WorkerOutputSink>,
        runner: Arc<CoreRunner>,
    ) -> Self {
        let (command_tx, command_rx) = std::sync::mpsc::sync_channel(TASK_QUEUE_CAPACITY);
        let inner = Arc::new(WorkerInner {
            shared: Mutex::new(Shared {
                phase: WorkerPhase::Idle,
                command_tx: Some(command_tx),
                thread: None,
            }),
            completion: watch::channel(WorkerCloseCompletion::Pending).0,
        });
        let thread_inner = Arc::clone(&inner);
        let handle = thread::Builder::new()
            .name(WORKER_THREAD_NAME.into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    worker_loop(command_rx, output_sink, runner, Arc::clone(&thread_inner));
                }));
                if let Err(payload) = result {
                    thread_inner.shared.lock().unwrap().phase = WorkerPhase::Fatal;
                    thread_inner
                        .completion
                        .send_replace(WorkerCloseCompletion::Fatal);
                    resume_unwind(payload);
                }
            })
            .expect("failed to spawn dedicated inspection worker thread");
        inner.shared.lock().unwrap().thread = Some(handle);
        Self { inner }
    }

    /// Atomically accepts a task only while the Worker is idle.
    pub(crate) fn submit(&self, task: ExecuteInspection) -> Result<(), WorkerProtocolError> {
        let id = task.metadata.inspection_id();
        let mut shared = self.inner.shared.lock().unwrap();
        match shared.phase {
            WorkerPhase::Idle => {}
            WorkerPhase::Running(_) | WorkerPhase::OutcomePending(_) => {
                return Err(WorkerProtocolError::NotIdle);
            }
            WorkerPhase::Closing | WorkerPhase::Closed | WorkerPhase::Fatal => {
                return Err(WorkerProtocolError::ClosingOrClosed);
            }
        }
        shared.phase = WorkerPhase::Running(id);
        let send_result = shared
            .command_tx
            .as_ref()
            .expect("idle worker must have a command sender")
            .try_send(WorkerCommand::Execute(task));
        if send_result.is_err() {
            return Err(WorkerProtocolError::CommandChannelClosed);
        }
        Ok(())
    }

    /// Closes an idle Worker and asynchronously waits for its OS thread to exit.
    pub(crate) async fn close(&self) -> Result<InspectionWorkerClosed, WorkerProtocolError> {
        {
            let mut completion = self.inner.completion.subscribe();
            let join = {
                let mut shared = self.inner.shared.lock().unwrap();
                match shared.phase {
                    WorkerPhase::Idle => {
                        shared.phase = WorkerPhase::Closing;
                        let sender = shared
                            .command_tx
                            .take()
                            .expect("idle worker sender missing");
                        sender
                            .send(WorkerCommand::Close)
                            .map_err(|_| WorkerProtocolError::CommandChannelClosed)?;
                        shared.thread.take()
                    }
                    WorkerPhase::Closing => None,
                    WorkerPhase::Closed => return Ok(InspectionWorkerClosed),
                    WorkerPhase::Fatal => panic!("inspection worker thread failed during close"),
                    WorkerPhase::Running(_) | WorkerPhase::OutcomePending(_) => {
                        return Err(WorkerProtocolError::NotIdle);
                    }
                }
            };
            if let Some(join) = join {
                let thread_result = tokio::task::spawn_blocking(move || join.join())
                    .await
                    .expect("inspection worker join waiter panicked");
                if thread_result.is_err() {
                    self.inner.shared.lock().unwrap().phase = WorkerPhase::Fatal;
                    self.inner
                        .completion
                        .send_replace(WorkerCloseCompletion::Fatal);
                    panic!("inspection worker thread panicked");
                }
                self.inner.shared.lock().unwrap().phase = WorkerPhase::Closed;
                self.inner
                    .completion
                    .send_replace(WorkerCloseCompletion::Closed);
                return Ok(InspectionWorkerClosed);
            }
            match *completion
                .wait_for(|completed| *completed != WorkerCloseCompletion::Pending)
                .await
                .expect("inspection worker close completion sender dropped")
            {
                WorkerCloseCompletion::Closed => Ok(InspectionWorkerClosed),
                WorkerCloseCompletion::Fatal => {
                    panic!("inspection worker thread failed during close")
                }
                WorkerCloseCompletion::Pending => unreachable!(),
            }
        }
    }
}

fn worker_loop(
    command_rx: std::sync::mpsc::Receiver<WorkerCommand>,
    output_sink: Arc<WorkerOutputSink>,
    runner: Arc<CoreRunner>,
    inner: Arc<WorkerInner>,
) {
    while let Ok(command) = command_rx.recv() {
        match command {
            WorkerCommand::Execute(task) => {
                let inspection_id = task.metadata.inspection_id();
                let outcome = match runner(&task) {
                    InspectionCoreOutcome::Completed(output) => {
                        WorkerOutcome::Completed(inspection_id, output)
                    }
                    InspectionCoreOutcome::Failed(error) => {
                        WorkerOutcome::Failed(inspection_id, error)
                    }
                    InspectionCoreOutcome::Cancelled => WorkerOutcome::Cancelled(inspection_id),
                };
                {
                    let mut shared = inner.shared.lock().unwrap();
                    assert_eq!(shared.phase, WorkerPhase::Running(inspection_id));
                    shared.phase = WorkerPhase::OutcomePending(inspection_id);
                }
                output_sink(WorkerOutputEnvelope {
                    outcome,
                    receipt: WorkerOutcomeReceipt {
                        inspection_id,
                        worker: Arc::clone(&inner),
                    },
                });
            }
            WorkerCommand::Close => break,
        }
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
