//! Lifecycle policy for a future isolated video process group.
//!
//! This state machine does not start or stop processes. Its caller must attach
//! the extractor to an owned process group before any extractor code can run,
//! and report quiescence only after the operating system confirms the whole
//! group has no remaining processes. Errors must not be reported as quiescence.
//! Startup and cancellation must be serialized: a cancelled Starting phase must
//! not leave a process already created or allow an in-flight spawn to resume.
//! Publication and cancellation must also be serialized across the filesystem
//! operation and the corresponding state update. No publication may proceed
//! after cancellation; a completed publication cannot subsequently be cancelled.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Starting,
    Running,
    Draining { leader_succeeded: bool },
    Terminating,
    ReadyToPublish,
    Finished(Outcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    TerminateGroup,
}

#[derive(Debug)]
pub(crate) struct VideoLifecycle {
    phase: Phase,
}

impl VideoLifecycle {
    pub(crate) fn new() -> Self {
        Self {
            phase: Phase::Starting,
        }
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// Record a successful atomic launch or a suspended, attached process.
    /// Startup and cancellation must remain serialized through this transition.
    pub(crate) fn attached(&mut self) -> Result<(), &'static str> {
        if self.phase != Phase::Starting {
            return Err("invalid video lifecycle transition");
        }
        self.phase = Phase::Running;
        Ok(())
    }

    /// Record a failed launch only when it cannot have left a running process.
    /// If cleanup is uncertain, do not call this or inspect staged output.
    pub(crate) fn start_failed(&mut self) -> Result<(), &'static str> {
        if self.phase != Phase::Starting {
            return Err("invalid video lifecycle transition");
        }
        self.phase = Phase::Finished(Outcome::Failed);
        Ok(())
    }

    /// Cancellation before attachment prevents startup; afterwards it requires
    /// group termination and a separate quiescence confirmation. Repeated
    /// cancellation requests termination again so callers can retry an error;
    /// a failed request must never be treated as an empty group.
    pub(crate) fn cancel(&mut self) -> Action {
        match self.phase {
            Phase::Starting => {
                self.phase = Phase::Finished(Outcome::Cancelled);
                Action::None
            }
            Phase::Running | Phase::Draining { .. } => {
                self.phase = Phase::Terminating;
                Action::TerminateGroup
            }
            Phase::Terminating => Action::TerminateGroup,
            Phase::ReadyToPublish => {
                self.phase = Phase::Finished(Outcome::Cancelled);
                Action::None
            }
            Phase::Finished(_) => Action::None,
        }
    }

    pub(crate) fn leader_exited(&mut self, success: bool) -> Result<(), &'static str> {
        match self.phase {
            Phase::Running => {
                self.phase = Phase::Draining {
                    leader_succeeded: success,
                };
                Ok(())
            }
            // A cancellation wins even if the process reports success later.
            Phase::Terminating => Ok(()),
            _ => Err("invalid video lifecycle transition"),
        }
    }

    /// Call only after OS-confirmed group quiescence, never on timeout or error.
    pub(crate) fn group_empty(&mut self) -> Result<(), &'static str> {
        self.phase = match self.phase {
            Phase::Draining {
                leader_succeeded: true,
            } => Phase::ReadyToPublish,
            Phase::Draining {
                leader_succeeded: false,
            } => Phase::Finished(Outcome::Failed),
            Phase::Terminating => Phase::Finished(Outcome::Cancelled),
            _ => return Err("invalid video lifecycle transition"),
        };
        Ok(())
    }

    /// Record publication only after the no-replace operation has succeeded.
    /// The caller must serialize that operation and this transition with cancel.
    pub(crate) fn published(&mut self) -> Result<(), &'static str> {
        if self.phase != Phase::ReadyToPublish {
            return Err("invalid video lifecycle transition");
        }
        self.phase = Phase::Finished(Outcome::Succeeded);
        Ok(())
    }

    /// Record a terminal validation or publication error. A destination conflict
    /// can instead leave the phase unchanged while the caller selects a new name.
    pub(crate) fn publication_failed(&mut self) -> Result<(), &'static str> {
        if self.phase != Phase::ReadyToPublish {
            return Err("invalid video lifecycle transition");
        }
        self.phase = Phase::Finished(Outcome::Failed);
        Ok(())
    }
}

/// Serializes cancellation with the filesystem publication operation. Construct
/// only after quiescence; the caller must retain exclusive control of staging.
/// Poisoning is an error: publication may already have occurred and callers
/// must reconcile the destination before retrying or reporting an outcome.
pub(crate) struct PublicationGate {
    lifecycle: std::sync::Mutex<VideoLifecycle>,
}

impl PublicationGate {
    pub(crate) fn new(lifecycle: VideoLifecycle) -> Result<Self, &'static str> {
        if lifecycle.phase() != Phase::ReadyToPublish {
            return Err("video is not ready to publish");
        }
        Ok(Self {
            lifecycle: std::sync::Mutex::new(lifecycle),
        })
    }

    pub(crate) fn cancel(&self) -> Result<Phase, &'static str> {
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "publication state uncertain")?;
        lifecycle.cancel();
        Ok(lifecycle.phase())
    }

    /// An ordinary operation error leaves staging available for retry or
    /// cancellation. The callback must return success only after publication.
    pub(crate) fn publish<T, E>(
        &self,
        operation: impl FnOnce() -> Result<T, E>,
    ) -> Result<Result<T, E>, &'static str> {
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "publication state uncertain")?;
        if lifecycle.phase() != Phase::ReadyToPublish {
            return Err("video is not ready to publish");
        }
        match operation() {
            Ok(value) => {
                lifecycle.published()?;
                Ok(Ok(value))
            }
            Err(error) => Ok(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_leader_does_not_complete_until_group_is_empty() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        assert!(lifecycle.group_empty().is_err());
        lifecycle.leader_exited(true).unwrap();
        assert_eq!(
            lifecycle.phase(),
            Phase::Draining {
                leader_succeeded: true
            }
        );
        assert_eq!(lifecycle.group_empty(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::ReadyToPublish);
        assert!(lifecycle.group_empty().is_err());
        assert_eq!(lifecycle.published(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Succeeded));
        assert_eq!(lifecycle.cancel(), Action::None);
    }

    #[test]
    fn cancellation_wins_after_leader_exit_and_waits_for_group() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        lifecycle.leader_exited(true).unwrap();
        assert_eq!(lifecycle.cancel(), Action::TerminateGroup);
        assert_eq!(lifecycle.phase(), Phase::Terminating);
        assert_eq!(lifecycle.cancel(), Action::TerminateGroup);
        assert_eq!(lifecycle.group_empty(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Cancelled));
    }

    #[test]
    fn cancellation_before_attachment_forbids_start() {
        let mut lifecycle = VideoLifecycle::new();
        assert_eq!(lifecycle.cancel(), Action::None);
        assert!(lifecycle.attached().is_err());
        assert!(lifecycle.group_empty().is_err());
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Cancelled));
    }

    #[test]
    fn cancellation_before_leader_exit_cannot_become_success() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        assert_eq!(lifecycle.cancel(), Action::TerminateGroup);
        lifecycle.leader_exited(true).unwrap();
        assert_eq!(lifecycle.group_empty(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Cancelled));
    }

    #[test]
    fn failed_leader_stays_failed_after_group_is_empty() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        lifecycle.leader_exited(false).unwrap();
        assert_eq!(lifecycle.group_empty(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Failed));
        assert_eq!(lifecycle.cancel(), Action::None);
    }

    #[test]
    fn failed_termination_can_be_retried_without_completing() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        assert_eq!(lifecycle.cancel(), Action::TerminateGroup);
        // The caller reports no quiescence when termination or querying fails.
        assert_eq!(lifecycle.phase(), Phase::Terminating);
        assert_eq!(lifecycle.cancel(), Action::TerminateGroup);
        assert_eq!(lifecycle.phase(), Phase::Terminating);
        assert_eq!(lifecycle.group_empty(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Cancelled));
        assert_eq!(lifecycle.cancel(), Action::None);
    }

    #[test]
    fn failed_start_is_terminal_and_cannot_attach_or_succeed() {
        let mut lifecycle = VideoLifecycle::new();
        assert_eq!(lifecycle.start_failed(), Ok(()));
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Failed));
        assert!(lifecycle.attached().is_err());
        assert!(lifecycle.leader_exited(true).is_err());
        assert!(lifecycle.group_empty().is_err());
        assert_eq!(lifecycle.cancel(), Action::None);
    }

    #[test]
    fn start_failure_cannot_override_launched_or_cancelled_state() {
        let mut running = VideoLifecycle::new();
        running.attached().unwrap();
        assert!(running.start_failed().is_err());
        assert_eq!(running.phase(), Phase::Running);

        let mut cancelled = VideoLifecycle::new();
        cancelled.cancel();
        assert!(cancelled.start_failed().is_err());
        assert_eq!(cancelled.phase(), Phase::Finished(Outcome::Cancelled));
    }

    #[test]
    fn cancellation_after_quiescence_prevents_publication() {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        lifecycle.leader_exited(true).unwrap();
        lifecycle.group_empty().unwrap();
        assert_eq!(lifecycle.cancel(), Action::None);
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Cancelled));
        assert!(lifecycle.published().is_err());
    }

    #[test]
    fn publication_failure_cannot_become_success() {
        let mut lifecycle = VideoLifecycle::new();
        assert!(lifecycle.published().is_err());
        assert!(lifecycle.publication_failed().is_err());
        lifecycle.attached().unwrap();
        lifecycle.leader_exited(true).unwrap();
        lifecycle.group_empty().unwrap();
        lifecycle.publication_failed().unwrap();
        assert_eq!(lifecycle.phase(), Phase::Finished(Outcome::Failed));
        assert!(lifecycle.published().is_err());
    }

    fn ready_gate() -> PublicationGate {
        let mut lifecycle = VideoLifecycle::new();
        lifecycle.attached().unwrap();
        lifecycle.leader_exited(true).unwrap();
        lifecycle.group_empty().unwrap();
        PublicationGate::new(lifecycle).unwrap()
    }

    #[test]
    fn publication_gate_refuses_work_after_cancellation_and_allows_retry() {
        assert!(PublicationGate::new(VideoLifecycle::new()).is_err());
        let gate = ready_gate();
        assert_eq!(
            gate.publish(|| Err::<(), _>("conflict")),
            Ok(Err("conflict"))
        );
        assert_eq!(gate.cancel(), Ok(Phase::Finished(Outcome::Cancelled)));
        assert!(gate
            .publish(|| -> Result<(), ()> { panic!("cancelled publication must not execute") })
            .is_err());
    }

    #[test]
    fn publication_gate_serializes_success_before_cancellation() {
        use std::sync::{mpsc, Arc};
        let gate = Arc::new(ready_gate());
        let (entered_tx, entered_rx) = mpsc::channel();
        let (finish_tx, finish_rx) = mpsc::channel();
        let publisher = {
            let gate = gate.clone();
            std::thread::spawn(move || {
                gate.publish(|| {
                    entered_tx.send(()).unwrap();
                    finish_rx.recv().unwrap();
                    Ok::<_, ()>(())
                })
            })
        };
        entered_rx.recv().unwrap();
        let canceller = {
            let gate = gate.clone();
            std::thread::spawn(move || gate.cancel())
        };
        finish_tx.send(()).unwrap();
        assert_eq!(publisher.join().unwrap(), Ok(Ok(())));
        assert_eq!(
            canceller.join().unwrap(),
            Ok(Phase::Finished(Outcome::Succeeded))
        );
    }

    #[test]
    fn poisoned_publication_never_retries_or_reports_cancelled() {
        let gate = ready_gate();
        let _ = std::panic::catch_unwind(|| {
            let _ = gate.publish(|| -> Result<(), ()> { panic!("publication outcome unknown") });
        });
        assert!(gate.cancel().is_err());
        assert!(gate.publish(|| Ok::<_, ()>(())).is_err());
    }
}
