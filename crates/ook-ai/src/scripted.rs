//! The scripted provider (slice 11, #266): a recorded transcript replayed through the real
//! [`read_stream`] and the provider's own parser, a chunk at a time as the test releases them,
//! never over the network. Only with the `testing` feature, which `ook-ui`'s `testing` turns on;
//! the apps never do.
//!
//! The test holds the [`Script`] and hands the app an [`AnyProvider::Scripted`] built from it
//! ([`Script::provider`]). Each stream records the messages it was sent, then reads the chunks
//! released so far, and waits (without blocking its thread, so the chat's runtime can abort it)
//! for the next. A script can end its body with an I/O error after N chunks, as a socket that
//! drops mid-reply does.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use ook_core::ai::Provider;

use crate::stream::{Chunks, Parse, read_stream};
use crate::{AnyProvider, ChatError, ChatProvider, Message, Progress, Reply, completions, gemini};

/// A transcript to replay, shared by the test and the provider(s) built from it.
#[derive(Clone)]
pub struct Script {
    shared: Arc<Shared>,
    provider: Provider,
    parse: Parse,
}

impl std::fmt::Debug for Script {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state();
        f.debug_struct("Script")
            .field("chunks", &state.chunks.len())
            .field("released", &state.released)
            .field("read", &state.read)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Signalled whenever a stream reads, parks or ends: what [`Script::wait_parked`] waits on.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The body's chunks, in order; the next to read is at `read`.
    chunks: Vec<Vec<u8>>,
    /// How many chunks the test has let the stream read.
    released: usize,
    /// How many chunks the stream has read.
    read: usize,
    /// The body fails with an I/O error once this many chunks are read.
    fail_after: Option<usize>,
    /// The stream is waiting for a chunk the test hasn't released.
    parked: bool,
    /// How many streams have read their body to its end (or its error).
    ended: usize,
    /// What each stream was sent, in order.
    sent: Vec<Vec<Message>>,
    /// The waiting stream's waker, woken by a release.
    waker: Option<std::task::Waker>,
}

impl Script {
    /// `chunks` as the body of `provider`'s reply, read by that provider's parser. None is
    /// released yet.
    pub fn new(provider: Provider, chunks: impl IntoIterator<Item = Vec<u8>>) -> Script {
        let parse: Parse = match provider {
            Provider::OpenAi => completions::event,
            Provider::Gemini => gemini::event,
        };
        let shared = Shared::default();
        shared.state.lock().expect("a fresh lock").chunks = chunks.into_iter().collect();
        Script {
            shared: Arc::new(shared),
            provider,
            parse,
        }
    }

    /// A recorded transcript as `provider`'s body, one chunk per server-sent event (each ending at
    /// its blank line).
    pub fn events(provider: Provider, transcript: &[u8]) -> Script {
        let mut chunks = Vec::new();
        let mut start = 0;
        for at in 0..transcript.len() {
            if transcript[at..].starts_with(b"\n\n") {
                chunks.push(transcript[start..at + 2].to_vec());
                start = at + 2;
            }
        }
        if start < transcript.len() {
            chunks.push(transcript[start..].to_vec());
        }
        Script::new(provider, chunks)
    }

    /// The body ends with an I/O error once `n` chunks have been read: a connection dropped
    /// mid-reply.
    pub fn fail_after(self, n: usize) -> Script {
        self.state().fail_after = Some(n);
        self
    }

    /// The provider the app streams from.
    pub fn provider(&self) -> AnyProvider {
        AnyProvider::Scripted(Scripted { script: self.clone() })
    }

    /// Lets the stream read `n` more chunks.
    pub fn release(&self, n: usize) {
        let waker = {
            let mut state = self.state();
            state.released += n;
            // Not waiting any more: [`Script::wait_parked`] waits for it to read these first.
            state.parked = false;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Lets the stream read the whole body.
    pub fn release_all(&self) {
        let left = {
            let state = self.state();
            state.chunks.len().saturating_sub(state.released)
        };
        // One more than the body holds: its end (or a failure after its last chunk) is read too.
        self.release(left + 1);
    }

    /// How many chunks the body has.
    pub fn len(&self) -> usize {
        self.state().chunks.len()
    }

    /// Whether the body has no chunks.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What each stream was sent, in order.
    pub fn sent(&self) -> Vec<Vec<Message>> {
        self.state().sent.clone()
    }

    /// How many streams have read to their body's end or its error.
    pub fn ended(&self) -> usize {
        self.state().ended
    }

    /// Waits up to `timeout` until the stream has read everything released since the last
    /// [`Script::release`] and waits for more, or `ended` streams have ended: everything it read
    /// has gone to `on_progress` by then. Returns whether it got there.
    pub fn wait_parked(&self, ended: usize, timeout: Duration) -> bool {
        let state = self.state();
        let (state, _) = self
            .shared
            .changed
            .wait_timeout_while(state, timeout, |s| !(s.parked || s.ended >= ended))
            .unwrap_or_else(|e| e.into_inner());
        state.parked || state.ended >= ended
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The provider a [`Script`] replays through ([`AnyProvider::Scripted`]).
#[derive(Clone, Debug)]
pub struct Scripted {
    script: Script,
}

impl ChatProvider for Scripted {
    async fn stream(&self, messages: &[Message], on_progress: impl FnMut(Progress<'_>)) -> Result<Reply, ChatError> {
        self.script.state().sent.push(messages.to_vec());
        let mut body = Body { script: &self.script };
        let reply = read_stream(&mut body, self.script.provider, self.script.parse, on_progress).await;
        self.script.state().ended += 1;
        self.script.shared.changed.notify_all();
        reply
    }
}

/// The body as the stream reads it.
struct Body<'a> {
    script: &'a Script,
}

impl Chunks for Body<'_> {
    type Chunk = Vec<u8>;

    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, reqwest::Error> {
        Next { script: self.script }.await
    }
}

/// The next chunk, once released.
struct Next<'a> {
    script: &'a Script,
}

impl Future for Next<'_> {
    type Output = Result<Option<Vec<u8>>, reqwest::Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let script = self.script;
        let mut state = script.state();
        if state.read >= state.released {
            state.parked = true;
            state.waker = Some(cx.waker().clone());
            drop(state);
            script.shared.changed.notify_all();
            return Poll::Pending;
        }
        state.parked = false;
        let next = if state.fail_after.is_some_and(|n| state.read >= n) {
            Err(io_error())
        } else {
            Ok(state.chunks.get(state.read).cloned())
        };
        state.read += 1;
        Poll::Ready(next)
    }
}

/// What reqwest gives a body that fails mid-read: a `reqwest::Error`, here made from a request
/// that can't be built (reqwest makes none public). `read_stream` makes it the same
/// [`ChatError::Dropped`](crate::ChatError::Dropped) a dropped socket is, and the reader never sees
/// its message.
fn io_error() -> reqwest::Error {
    reqwest::Client::new()
        .get("not a url")
        .build()
        .expect_err("a request with no URL can't be built")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{Conversation, Status};
    use crate::stream::replay::{Seen, text};

    const PLAIN: &[u8] = include_bytes!("../tests/transcripts/openai/plain.sse");
    const GEMINI_PLAIN: &[u8] = include_bytes!("../tests/transcripts/gemini/plain.sse");
    const OPENAI_ERROR: &[u8] = include_bytes!("../tests/transcripts/openai/error.sse");
    const GEMINI_ERROR: &[u8] = include_bytes!("../tests/transcripts/gemini/error.sse");

    fn stream(provider: &AnyProvider, messages: &[Message]) -> (Result<String, String>, Vec<Seen>) {
        let mut seen = Vec::new();
        let reply = pollster::block_on(provider.stream(messages, |p| {
            seen.push(match p {
                Progress::Thinking => Seen::Thinking,
                Progress::Text(t) => Seen::Text(t.to_owned()),
            })
        }));
        (reply.map(|r| r.text).map_err(|e| e.to_string()), seen)
    }

    /// The scripted provider replays a recorded transcript through `read_stream` and the
    /// provider's own parser, as the HTTP one reads a live body: the same pieces and reply as
    /// the transcript tests', for each provider, and it records what it was sent.
    #[test]
    fn a_scripted_reply_streams_through_read_stream() {
        let question = [Message::user("Which city?")];

        let openai = Script::events(Provider::OpenAi, PLAIN);
        openai.release_all();
        assert_eq!(
            stream(&openai.provider(), &question),
            (
                Ok("Ankh-Morpork — Анк-Морпорк.".into()),
                vec![text("Ankh-Morpork"), text(" — Анк-"), text("Морпорк.")],
            )
        );
        assert_eq!(openai.sent(), [question.to_vec()]);

        let gemini = Script::events(Provider::Gemini, GEMINI_PLAIN);
        gemini.release_all();
        let (reply, _) = stream(&gemini.provider(), &question);
        assert!(reply.as_ref().is_ok_and(|r| !r.is_empty()), "{reply:?}");
    }

    /// What the chat makes of a streamed reply: each piece appended to the reply in progress, then
    /// settled with the outcome, as `ook-ui`'s drain does.
    fn chat_after(provider: &AnyProvider) -> Conversation {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        let messages = chat.messages().to_vec();
        let mut pieces = Vec::new();
        let outcome = pollster::block_on(provider.stream(&messages, |p| {
            if let Progress::Text(t) = p {
                pieces.push(t.to_owned());
            }
        }));
        for piece in pieces {
            chat.append(&piece);
        }
        chat.settle(outcome);
        chat
    }

    /// Decision 6: a socket that fails mid-body keeps the text that came, as a message, with "the
    /// connection dropped" under it; the question stays, and goes again with the partial.
    #[test]
    fn a_dropped_connection_keeps_the_partial() {
        let script = Script::events(Provider::OpenAi, PLAIN).fail_after(3);
        script.release_all();

        let mut chat = chat_after(&script.provider());

        assert_eq!(
            chat.messages(),
            [Message::user("Which city?"), Message::assistant("Ankh-Morpork — Анк-")]
        );
        assert_eq!(
            chat.status(),
            &Status::Failed("The connection to OpenAI dropped.".to_owned())
        );
        assert!(chat.ask("And the river?"), "a failed chat takes the next question");
        assert_eq!(chat.messages().len(), 3, "with the partial as history");
    }

    /// Decision 6, for an `error` payload after a 200 (OpenAI's and Gemini's): the partial is kept,
    /// never passed off as a complete reply, and the error is the provider's message.
    #[test]
    fn an_error_payload_keeps_the_partial() {
        for (provider, transcript, shown) in [
            (
                Provider::OpenAi,
                OPENAI_ERROR,
                "OpenAI stopped the reply: The server had an error while processing your request. \
                 Sorry about that!",
            ),
            (
                Provider::Gemini,
                GEMINI_ERROR,
                "Gemini stopped the reply: The model is overloaded. Please try again later.",
            ),
        ] {
            let script = Script::events(provider, transcript);
            script.release_all();

            let chat = chat_after(&script.provider());

            assert_eq!(
                chat.messages(),
                [Message::user("Which city?"), Message::assistant("Ankh-")],
                "{provider:?}"
            );
            assert_eq!(chat.status(), &Status::Failed(shown.to_owned()), "{provider:?}");
        }
    }
}
