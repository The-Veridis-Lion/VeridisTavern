use crate::dto::chat_history_dto::ChatHistoryLocator;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};

use tt_ports::generation_background::{GenerationBackgroundOutcome, GenerationBackgroundRuntime};

const PROGRESS_REPORT_STEP_BYTES: u64 = 4 * 1024;
// Keep the *existing* foreground/background task during the interval between
// upstream EOF and the page's awaited message/render listeners. A short tail
// covers detached GENERATION_ENDED callbacks; a native deadline bounds both.
const MAX_POSTPROCESS_HANDOFF: Duration = Duration::from_secs(30);
const POSTPROCESS_TAIL: Duration = Duration::from_secs(5);

pub(super) type FrontendTurn = Option<Arc<ChatHistoryLocator>>;
pub(super) struct FrontendHandoff {
    receiver: watch::Receiver<FrontendTurn>,
    ticket: Arc<ChatHistoryLocator>,
}
impl FrontendHandoff {
    pub(super) fn capture(sender: &watch::Sender<FrontendTurn>) -> Option<Self> {
        let receiver = sender.subscribe();
        let ticket = receiver.borrow().clone()?;
        Some(Self { receiver, ticket })
    }
    async fn wait(mut self, deadline: Instant, tail: Duration) {
        // The Arc is a turn epoch, not merely a filename; a new generation
        // of the same chat must never renew the previous handoff.
        let released = timeout_at(
            deadline,
            self.receiver.wait_for(|current| {
                current
                    .as_ref()
                    .is_none_or(|active| !Arc::ptr_eq(active, &self.ticket))
            }),
        )
        .await
        .is_ok();
        if released {
            sleep_until(deadline.min(Instant::now() + tail)).await;
        }
    }
}

pub(super) struct GenerationBackgroundLease {
    runtime: Option<Arc<dyn GenerationBackgroundRuntime>>,
    task_id: String,
    last_reported_units: u64,
}

impl GenerationBackgroundLease {
    pub(super) fn start(
        runtime: Option<&Arc<dyn GenerationBackgroundRuntime>>,
        task_id: &str,
        user_visible: bool,
    ) -> Self {
        let runtime = runtime.and_then(|runtime| {
            if let Err(error) = runtime.start(task_id, user_visible) {
                tracing::warn!(
                    task_id,
                    "Failed to protect AI generation in background: {error}"
                );
                return None;
            }
            Some(runtime.clone())
        });

        Self {
            runtime,
            task_id: task_id.to_string(),
            last_reported_units: 0,
        }
    }

    pub(super) fn report_progress(&mut self, completed_units: u64) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        if self.last_reported_units != 0
            && completed_units.saturating_sub(self.last_reported_units) < PROGRESS_REPORT_STEP_BYTES
        {
            return;
        }

        self.last_reported_units = completed_units;
        if let Err(error) = runtime.report_progress(&self.task_id, completed_units) {
            tracing::warn!(
                task_id = self.task_id,
                "Failed to report AI generation background progress: {error}"
            );
        }
    }

    pub(super) fn complete(
        mut self,
        outcome: GenerationBackgroundOutcome,
        notify_completion: bool,
    ) {
        self.finish(outcome, notify_completion);
    }

    pub(super) fn complete_with_handoff(
        self,
        outcome: GenerationBackgroundOutcome,
        notify_completion: bool,
        handoff: Option<FrontendHandoff>,
    ) {
        self.complete_with_handoff_for(
            outcome,
            notify_completion,
            handoff,
            MAX_POSTPROCESS_HANDOFF,
            POSTPROCESS_TAIL,
        );
    }

    fn complete_with_handoff_for(
        self,
        outcome: GenerationBackgroundOutcome,
        notify_completion: bool,
        handoff: Option<FrontendHandoff>,
        maximum: Duration,
        tail: Duration,
    ) {
        if self.runtime.is_some()
            && notify_completion
            && matches!(outcome, GenerationBackgroundOutcome::Succeeded)
            && let Some(handoff) = handoff
        {
            let deadline = Instant::now() + maximum;
            tokio::spawn(async move {
                handoff.wait(deadline, tail).await;
                self.complete(outcome, notify_completion);
            });
            return;
        }
        // Quiet generations, failures, cancellations, detached calls and
        // desktops must retain the normal prompt release semantics.
        self.complete(outcome, notify_completion);
    }

    fn finish(&mut self, outcome: GenerationBackgroundOutcome, notify_completion: bool) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };

        if let Err(error) = runtime.finish(&self.task_id, outcome, notify_completion) {
            tracing::warn!(
                task_id = self.task_id,
                "Failed to release AI generation background protection: {error}"
            );
        }
    }
}

impl Drop for GenerationBackgroundLease {
    fn drop(&mut self) {
        self.finish(GenerationBackgroundOutcome::Cancelled, false);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tt_domain::errors::DomainError;

    use super::*;

    #[derive(Default)]
    struct RecordingRuntime {
        events: Mutex<Vec<String>>,
    }

    impl GenerationBackgroundRuntime for RecordingRuntime {
        fn start(&self, task_id: &str, _user_visible: bool) -> Result<(), DomainError> {
            self.events.lock().unwrap().push(format!("start:{task_id}"));
            Ok(())
        }

        fn report_progress(&self, task_id: &str, completed_units: u64) -> Result<(), DomainError> {
            self.events
                .lock()
                .unwrap()
                .push(format!("progress:{task_id}:{completed_units}"));
            Ok(())
        }

        fn finish(
            &self,
            task_id: &str,
            outcome: GenerationBackgroundOutcome,
            notify_completion: bool,
        ) -> Result<(), DomainError> {
            self.events
                .lock()
                .unwrap()
                .push(format!("finish:{task_id}:{outcome:?}:{notify_completion}"));
            Ok(())
        }
    }

    #[test]
    fn lease_throttles_progress_and_releases_native_runtime_once() {
        let recording = Arc::new(RecordingRuntime::default());
        let runtime: Arc<dyn GenerationBackgroundRuntime> = recording.clone();
        let mut lease = GenerationBackgroundLease::start(Some(&runtime), "request-1", true);

        lease.report_progress(1);
        lease.report_progress(PROGRESS_REPORT_STEP_BYTES);
        lease.report_progress(PROGRESS_REPORT_STEP_BYTES + 1);
        lease.report_progress(PROGRESS_REPORT_STEP_BYTES * 2 + 1);

        lease.complete(GenerationBackgroundOutcome::Succeeded, true);

        assert_eq!(
            *recording.events.lock().unwrap(),
            [
                "start:request-1",
                "progress:request-1:1",
                "progress:request-1:4097",
                "progress:request-1:8193",
                "finish:request-1:Succeeded:true",
            ]
        );
    }
    fn fixture_turn() -> Arc<ChatHistoryLocator> {
        Arc::new(ChatHistoryLocator::Group {
            chat_id: "synthetic".to_string(),
        })
    }

    async fn wait_for_finish(recording: &RecordingRuntime, task: &str) {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if recording
                    .events
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|event| event.starts_with(&format!("finish:{task}:")))
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn visible_completion_holds_native_lease_through_followup_and_releases_on_turn_finish() {
        let recording = Arc::new(RecordingRuntime::default());
        let runtime: Arc<dyn GenerationBackgroundRuntime> = recording.clone();
        let (turn, _) = watch::channel(Some(fixture_turn()));
        let main = GenerationBackgroundLease::start(Some(&runtime), "main", true);
        main.complete_with_handoff_for(
            GenerationBackgroundOutcome::Succeeded,
            true,
            FrontendHandoff::capture(&turn),
            Duration::from_secs(1),
            Duration::from_millis(10),
        );
        tokio::task::yield_now().await;
        let quiet = GenerationBackgroundLease::start(Some(&runtime), "quiet", false);
        assert_eq!(
            *recording.events.lock().unwrap(),
            ["start:main", "start:quiet"]
        );
        quiet.complete_with_handoff_for(
            GenerationBackgroundOutcome::Succeeded,
            false,
            FrontendHandoff::capture(&turn),
            Duration::from_secs(1),
            Duration::from_millis(10),
        );
        assert_eq!(
            *recording.events.lock().unwrap(),
            ["start:main", "start:quiet", "finish:quiet:Succeeded:false"]
        );
        turn.send_replace(None);
        wait_for_finish(&recording, "main").await;
        assert_eq!(
            *recording.events.lock().unwrap(),
            [
                "start:main",
                "start:quiet",
                "finish:quiet:Succeeded:false",
                "finish:main:Succeeded:true"
            ]
        );
    }

    #[tokio::test]
    async fn handoff_deadline_is_native_and_failed_cancelled_or_detached_requests_do_not_wait() {
        let recording = Arc::new(RecordingRuntime::default());
        let runtime: Arc<dyn GenerationBackgroundRuntime> = recording.clone();
        let (turn, _) = watch::channel(Some(fixture_turn()));
        let expired = GenerationBackgroundLease::start(Some(&runtime), "expired", true);
        expired.complete_with_handoff_for(
            GenerationBackgroundOutcome::Succeeded,
            true,
            FrontendHandoff::capture(&turn),
            Duration::from_millis(30),
            Duration::from_secs(1),
        );
        for (id, outcome) in [
            (
                "failed",
                GenerationBackgroundOutcome::Failed {
                    status_code: Some(429),
                },
            ),
            ("cancelled", GenerationBackgroundOutcome::Cancelled),
        ] {
            GenerationBackgroundLease::start(Some(&runtime), id, true).complete_with_handoff_for(
                outcome,
                true,
                FrontendHandoff::capture(&turn),
                Duration::from_secs(1),
                Duration::from_secs(1),
            );
            assert!(
                recording
                    .events
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|event| event.starts_with(&format!("finish:{id}:")))
            );
        }
        GenerationBackgroundLease::start(Some(&runtime), "detached", true)
            .complete_with_handoff_for(
                GenerationBackgroundOutcome::Succeeded,
                true,
                None,
                Duration::from_secs(1),
                Duration::from_secs(1),
            );
        assert!(
            recording
                .events
                .lock()
                .unwrap()
                .iter()
                .any(|event| event.starts_with("finish:detached:"))
        );
        wait_for_finish(&recording, "expired").await;
        assert!(turn.borrow().is_some()); // no page finish or JS timer needed
    }
}
