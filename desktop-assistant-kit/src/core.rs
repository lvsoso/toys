//! In-memory request state, independent of UI visibility and transport details.

pub type Id = u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentBlock {
    Text(String),
    Image(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RunKey {
    pub session_id: Id,
    pub request_id: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Starting,
    Streaming,
    Completed,
    Cancelled,
    Failed,
}

impl RunStatus {
    /// Only active states may accept transport events.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Starting | Self::Streaming)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub key: RunKey,
    pub retry_of: Option<RunKey>,
    pub input: Vec<ContentBlock>,
    pub answer: String,
    pub status: RunStatus,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEventKind {
    Delta(String),
    Completed,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamEvent {
    pub key: RunKey,
    pub kind: StreamEventKind,
}

#[derive(Debug)]
pub struct SessionState {
    session_id: Id,
    next_request: Id,
    runs: Vec<Run>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionState {
    pub fn new() -> Self {
        Self {
            session_id: 1,
            next_request: 1,
            runs: Vec::new(),
        }
    }

    pub fn session_id(&self) -> Id {
        self.session_id
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn active_key(&self) -> Option<RunKey> {
        self.runs
            .iter()
            .find(|run| run.key.session_id == self.session_id && run.status.is_active())
            .map(|run| run.key)
    }

    /// The most recent run, including a completed or cancelled run.
    pub fn current_run(&self) -> Option<&Run> {
        self.runs.last()
    }

    pub fn start(&mut self, input: Vec<ContentBlock>) -> Option<RunKey> {
        let has_content = input.iter().any(|block| match block {
            ContentBlock::Text(text) => !text.trim().is_empty(),
            ContentBlock::Image(_) => true,
        });
        if !has_content || self.active_key().is_some() {
            return None;
        }

        let next_request = self
            .next_request
            .checked_add(1)
            .expect("request ID counter exhausted");
        let key = RunKey {
            session_id: self.session_id,
            request_id: self.next_request,
        };
        self.runs.push(Run {
            key,
            retry_of: None,
            input,
            answer: String::new(),
            status: RunStatus::Starting,
            error: None,
        });
        self.next_request = next_request;
        Some(key)
    }

    /// Retry the last stopped/failed run without discarding its partial answer or identity.
    pub fn retry(&mut self) -> Option<RunKey> {
        let previous = self.current_run()?;
        if !matches!(previous.status, RunStatus::Cancelled | RunStatus::Failed) {
            return None;
        }
        let retry_of = previous.key;
        let input = previous.input.clone();
        let key = self.start(input)?;
        self.runs.last_mut()?.retry_of = Some(retry_of);
        Some(key)
    }

    /// Returns true only when an event is accepted by its matching active run.
    pub fn apply(&mut self, event: StreamEvent) -> bool {
        if event.key.session_id != self.session_id {
            return false;
        }
        let Some(run) = self
            .runs
            .iter_mut()
            .find(|run| run.key == event.key && run.status.is_active())
        else {
            return false;
        };

        match event.kind {
            StreamEventKind::Delta(text) => {
                run.status = RunStatus::Streaming;
                run.answer.push_str(&text);
            }
            StreamEventKind::Completed => run.status = RunStatus::Completed,
            StreamEventKind::Failed(error) => {
                run.status = RunStatus::Failed;
                run.error = Some(error);
            }
        }
        true
    }

    pub fn cancel(&mut self) -> Option<RunKey> {
        let key = self.active_key()?;
        let run = self.runs.iter_mut().find(|run| run.key == key)?;
        run.status = RunStatus::Cancelled;
        Some(key)
    }

    pub fn new_session(&mut self) {
        let next_session = self
            .session_id
            .checked_add(1)
            .expect("session ID counter exhausted");
        self.cancel();
        self.runs.clear();
        self.session_id = next_session;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_link_attempts_preserve_partial_answers_and_reject_old_events() {
        let mut state = SessionState::new();
        let input = vec![ContentBlock::Text("same question".into())];
        assert!(state.retry().is_none());
        let first = state.start(input.clone()).unwrap();
        assert!(state.retry().is_none());
        state.apply(StreamEvent {
            key: first,
            kind: StreamEventKind::Delta("partial".into()),
        });
        state.cancel();
        let stopped = state.current_run().unwrap().clone();
        let second = state.retry().unwrap();
        assert_ne!(first, second);
        assert_eq!(state.current_run().unwrap().retry_of, Some(first));
        assert_eq!(state.runs()[0], stopped);
        assert!(!state.apply(StreamEvent {
            key: first,
            kind: StreamEventKind::Delta("late".into())
        }));
        state.apply(StreamEvent {
            key: second,
            kind: StreamEventKind::Failed("timeout".into()),
        });
        let third = state.retry().unwrap();
        assert_ne!(second, third);
        assert_eq!(state.current_run().unwrap().retry_of, Some(second));
        assert_eq!(
            state
                .runs()
                .iter()
                .filter(|run| run.retry_of.is_none())
                .count(),
            1
        );
        state.apply(StreamEvent {
            key: third,
            kind: StreamEventKind::Completed,
        });
        assert!(state.retry().is_none());

        // Identical text submitted normally is a separate question, even after a retry.
        state.start(input).unwrap();
        assert!(state.current_run().unwrap().retry_of.is_none());
        assert_eq!(
            state
                .runs()
                .iter()
                .filter(|run| run.retry_of.is_none())
                .count(),
            2
        );
    }

    #[test]
    fn failure_is_terminal_and_preserves_input_for_an_explicit_retry() {
        let mut state = SessionState::new();
        let input = vec![ContentBlock::Text("question".into())];
        let key = state.start(input.clone()).unwrap();
        assert_eq!(state.current_run().unwrap().status, RunStatus::Starting);
        state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Failed("timeout".into()),
        });
        assert_eq!(state.current_run().unwrap().status, RunStatus::Failed);
        assert_eq!(
            state.current_run().unwrap().error.as_deref(),
            Some("timeout")
        );
        assert!(!state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Completed
        }));
        let retry = state.retry().unwrap();
        assert_ne!(key, retry);
        assert_eq!(state.current_run().unwrap().input, input);
        assert_eq!(state.current_run().unwrap().retry_of, Some(key));
        assert!(!state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Delta("late".into())
        }));
    }

    #[test]
    pub fn streams_text_in_order_and_completes() {
        let mut state = SessionState::default();
        assert_eq!(state.session_id(), 1);
        assert!(state.runs().is_empty());
        assert_eq!(state.active_key(), None);
        assert_eq!(state.current_run(), None);
        assert_eq!(state.cancel(), None);

        let input = vec![
            ContentBlock::Text("  你好  ".into()),
            ContentBlock::Image(42),
        ];
        let key = state.start(input.clone()).unwrap();
        assert_eq!(
            key,
            RunKey {
                session_id: 1,
                request_id: 1
            }
        );
        assert_eq!(state.active_key(), Some(key));
        assert_eq!(state.current_run().unwrap().input, input);
        assert_eq!(state.current_run().unwrap().status, RunStatus::Starting);
        assert!(state.current_run().unwrap().answer.is_empty());

        for text in ["你", "好", "，世界"] {
            assert!(state.apply(StreamEvent {
                key,
                kind: StreamEventKind::Delta(text.into()),
            }));
        }
        assert!(state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Completed
        }));
        assert_eq!(state.current_run().unwrap().answer, "你好，世界");
        assert_eq!(state.current_run().unwrap().status, RunStatus::Completed);
        assert_eq!(state.active_key(), None);
        assert_eq!(state.cancel(), None);
    }

    #[test]
    pub fn rejects_empty_and_unicode_whitespace_but_accepts_image_only_input() {
        let mut state = SessionState::new();
        for input in [
            vec![],
            vec![ContentBlock::Text(String::new())],
            vec![ContentBlock::Text(" \t\n\r\u{3000}\u{00a0}".into())],
            vec![
                ContentBlock::Text(" ".into()),
                ContentBlock::Text("\n".into()),
            ],
        ] {
            assert_eq!(state.start(input), None);
            assert!(state.runs().is_empty());
            assert_eq!(state.active_key(), None);
        }
        let input = vec![ContentBlock::Image(7)];
        let key = state.start(input.clone()).unwrap();
        assert_eq!(key.request_id, 1);
        assert_eq!(state.current_run().unwrap().input, input);
    }

    #[test]
    pub fn rejects_events_with_wrong_session_or_request_identity() {
        let mut state = SessionState::new();
        let key = state
            .start(vec![ContentBlock::Text("question".into())])
            .unwrap();
        let before = state.current_run().unwrap().clone();
        for wrong_key in [
            RunKey {
                session_id: key.session_id + 1,
                ..key
            },
            RunKey {
                request_id: key.request_id + 1,
                ..key
            },
        ] {
            for kind in [
                StreamEventKind::Delta("wrong".into()),
                StreamEventKind::Completed,
            ] {
                assert!(!state.apply(StreamEvent {
                    key: wrong_key,
                    kind
                }));
                assert_eq!(state.current_run(), Some(&before));
                assert_eq!(state.active_key(), Some(key));
            }
        }
    }

    #[test]
    pub fn completed_run_rejects_duplicate_completion_and_late_text() {
        let mut state = SessionState::new();
        let key = state
            .start(vec![ContentBlock::Text("question".into())])
            .unwrap();
        assert!(state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Delta("answer".into())
        }));
        assert!(state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Completed
        }));
        let completed = state.current_run().unwrap().clone();
        for kind in [
            StreamEventKind::Completed,
            StreamEventKind::Delta("late".into()),
        ] {
            assert!(!state.apply(StreamEvent { key, kind }));
            assert_eq!(state.current_run(), Some(&completed));
        }
        assert_eq!(state.active_key(), None);
    }

    #[test]
    pub fn cancellation_preserves_partial_answer_and_is_idempotent() {
        let mut state = SessionState::new();
        let input = vec![
            ContentBlock::Text("question".into()),
            ContentBlock::Image(9),
        ];
        let key = state.start(input.clone()).unwrap();
        assert!(state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Delta("partial".into())
        }));
        assert_eq!(state.cancel(), Some(key));
        assert_eq!(state.cancel(), None);
        assert_eq!(state.active_key(), None);
        assert_eq!(state.current_run().unwrap().status, RunStatus::Cancelled);
        assert_eq!(state.current_run().unwrap().answer, "partial");
        assert_eq!(state.current_run().unwrap().input, input);
        let cancelled = state.current_run().unwrap().clone();

        for kind in [
            StreamEventKind::Delta("late".into()),
            StreamEventKind::Completed,
        ] {
            assert!(!state.apply(StreamEvent { key, kind }));
            assert_eq!(state.current_run(), Some(&cancelled));
        }
        let next = state
            .start(vec![ContentBlock::Text("next question".into())])
            .unwrap();
        assert_eq!(next.request_id, key.request_id + 1);
        assert!(!state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Completed
        }));
        assert!(!state.apply(StreamEvent {
            key,
            kind: StreamEventKind::Delta("late again".into())
        }));
        assert_eq!(state.runs()[0], cancelled);
        assert!(state.current_run().unwrap().answer.is_empty());
        assert_eq!(state.active_key(), Some(next));
    }

    #[test]
    pub fn new_session_clears_runs_isolates_old_events_and_keeps_request_counter() {
        let mut state = SessionState::new();
        let old = state.start(vec![ContentBlock::Image(3)]).unwrap();
        assert!(state.apply(StreamEvent {
            key: old,
            kind: StreamEventKind::Delta("old answer".into())
        }));
        state.new_session();
        assert_eq!(state.session_id(), 2);
        assert!(state.runs().is_empty());
        assert_eq!(state.current_run(), None);
        assert_eq!(state.active_key(), None);
        assert_eq!(state.cancel(), None);
        assert!(!state.apply(StreamEvent {
            key: old,
            kind: StreamEventKind::Completed
        }));

        let new = state
            .start(vec![ContentBlock::Text("new question".into())])
            .unwrap();
        assert_eq!(
            new,
            RunKey {
                session_id: 2,
                request_id: 2
            }
        );
        for kind in [
            StreamEventKind::Delta("stale".into()),
            StreamEventKind::Completed,
        ] {
            assert!(!state.apply(StreamEvent { key: old, kind }));
        }
        assert_eq!(state.active_key(), Some(new));
        assert!(state.current_run().unwrap().answer.is_empty());
        assert!(state.apply(StreamEvent {
            key: new,
            kind: StreamEventKind::Completed
        }));
        state.new_session();
        state.new_session();
        let next = state.start(vec![ContentBlock::Image(4)]).unwrap();
        assert_eq!(
            next,
            RunKey {
                session_id: 4,
                request_id: 3
            }
        );
    }

    #[test]
    pub fn multiple_rounds_preserve_history_and_route_events_by_key() {
        let mut state = SessionState::new();
        let mut previous = None;
        for request_id in 1..=3 {
            let input = vec![ContentBlock::Text(format!("question {request_id}"))];
            let key = state.start(input.clone()).unwrap();
            assert_eq!(
                key,
                RunKey {
                    session_id: 1,
                    request_id
                }
            );
            if let Some(old) = previous {
                let history = state.runs().to_vec();
                for kind in [
                    StreamEventKind::Delta("stale".into()),
                    StreamEventKind::Completed,
                ] {
                    assert!(!state.apply(StreamEvent { key: old, kind }));
                    assert_eq!(state.runs(), history.as_slice());
                }
            }
            assert!(state.apply(StreamEvent {
                key,
                kind: StreamEventKind::Delta(format!("answer {request_id}"))
            }));
            assert!(state.apply(StreamEvent {
                key,
                kind: StreamEventKind::Completed
            }));
            assert_eq!(state.current_run().unwrap().input, input);
            previous = Some(key);
        }
        assert_eq!(state.runs().len(), 3);
        for (index, run) in state.runs().iter().enumerate() {
            assert_eq!(run.answer, format!("answer {}", index + 1));
            assert_eq!(run.status, RunStatus::Completed);
        }
        assert_eq!(state.current_run().unwrap().key, previous.unwrap());
        assert_eq!(state.active_key(), None);
    }

    #[test]
    pub fn duplicate_submissions_are_rejected_only_while_streaming_without_skipping_ids() {
        let mut state = SessionState::new();
        let input = vec![ContentBlock::Text("question".into())];
        let first = state.start(input.clone()).unwrap();
        assert!(state.apply(StreamEvent {
            key: first,
            kind: StreamEventKind::Delta("partial".into())
        }));
        let before = state.current_run().unwrap().clone();
        assert_eq!(state.start(input.clone()), None);
        assert_eq!(state.start(vec![ContentBlock::Image(8)]), None);
        assert_eq!(state.runs().len(), 1);
        assert_eq!(state.current_run(), Some(&before));
        assert_eq!(state.active_key(), Some(first));

        assert!(state.apply(StreamEvent {
            key: first,
            kind: StreamEventKind::Completed
        }));
        let second = state.start(input.clone()).unwrap();
        assert_eq!(second.request_id, first.request_id + 1);
        assert_eq!(second.session_id, first.session_id);
        assert_eq!(state.runs().len(), 2);
        assert_eq!(state.current_run().unwrap().input, input);
        assert!(state.current_run().unwrap().answer.is_empty());
        assert_eq!(state.active_key(), Some(second));
    }
}
