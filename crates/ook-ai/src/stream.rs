//! Reading a streamed reply, for every provider: the HTTP response's status, then its body's
//! chunks through [`SseBuffer`], each `data:` payload read by the provider's own parser into an
//! [`Event`]. Split from the HTTP call so tests replay recorded transcripts
//! (`tests/transcripts/<provider>/*.sse`) through the same code, and no test touches the network.
//! Moved out of `completions.rs` (#247) when Gemini came (#253).

use ook_core::ai::Provider;

use crate::sse::SseBuffer;
use crate::{ChatError, Progress, Reply, non_empty_reply, provider_message};

/// What one `data:` payload means, whichever provider sent it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// Reasoning with no text yet: "Thinking…".
    Thinking,
    /// A piece of the reply, never empty.
    Text(String),
    /// A payload with nothing to show (an opener, a closing chunk, usage).
    Nothing,
    /// The reply is complete (OpenAI's `[DONE]`; Gemini's ends with the body).
    Done,
    /// An `error` payload after a 200, with its `error.message` if it had one: the reply ends with
    /// [`ChatError::Stopped`].
    Error(Option<String>),
}

/// A provider's reading of one payload.
pub(crate) type Parse = fn(&str) -> Result<Event, serde_json::Error>;

/// Where a reply's body comes from, a chunk at a time: the HTTP response, or a recorded transcript
/// in tests. A trait rather than a closure so the futures stay `Send` (slice 11 spawns them on
/// tokio): an `AsyncFnMut` borrowing the response made them "not general enough" (#258).
pub(crate) trait Chunks {
    type Chunk: AsRef<[u8]>;

    /// The body's next chunk, or `None` at its end. An error is the connection failing mid-body.
    async fn next_chunk(&mut self) -> Result<Option<Self::Chunk>, reqwest::Error>;
}

impl Chunks for reqwest::Response {
    type Chunk = bytes::Bytes;

    async fn next_chunk(&mut self) -> Result<Option<bytes::Bytes>, reqwest::Error> {
        self.chunk().await
    }
}

/// Reads a streamed reply from its chunks, as they arrive, each payload read by `parse`. Each
/// piece of text and each reasoning chunk goes to `on_progress`. The reply ends at
/// [`Event::Done`], or with what came if the body ends first. An error payload or a connection
/// failing mid-body ends it with that error: the text already reported stays with the chat, which
/// keeps it (`Conversation::settle`, spec #264 decision 6).
pub(crate) async fn read_stream(
    chunks: &mut impl Chunks,
    provider: Provider,
    parse: Parse,
    mut on_progress: impl FnMut(Progress<'_>),
) -> Result<Reply, ChatError> {
    let mut sse = SseBuffer::default();
    let mut text = String::new();
    'stream: while let Some(chunk) = chunks
        .next_chunk()
        .await
        .map_err(|source| ChatError::Dropped { provider, source })?
    {
        for payload in sse.push(chunk.as_ref()) {
            match parse(&payload).map_err(|source| ChatError::Json { provider, source })? {
                Event::Thinking => on_progress(Progress::Thinking),
                Event::Text(delta) => {
                    on_progress(Progress::Text(&delta));
                    text.push_str(&delta);
                }
                Event::Nothing => {}
                Event::Done => break 'stream,
                Event::Error(message) => return Err(ChatError::Stopped { provider, message }),
            }
        }
    }

    non_empty_reply(provider, text)
}

/// Sends `request` and reads its reply ([`read_response`]). A request that never gets an answer
/// (no route, a connect timeout) is [`ChatError::Unreachable`].
pub(crate) async fn send(
    request: reqwest::RequestBuilder,
    provider: Provider,
    parse: Parse,
    on_progress: impl FnMut(Progress<'_>),
) -> Result<Reply, ChatError> {
    let response = request
        .send()
        .await
        .map_err(|source| ChatError::Unreachable { provider, source })?;
    read_response(response, provider, parse, on_progress).await
}

/// A response's reply: a non-2xx status is an [`ChatError::Api`] with the provider's own message
/// from its body (never the body itself), anything else is read as a stream.
pub(crate) async fn read_response(
    mut response: reqwest::Response,
    provider: Provider,
    parse: Parse,
    on_progress: impl FnMut(Progress<'_>),
) -> Result<Reply, ChatError> {
    let status = response.status();
    if !status.is_success() {
        // A body that can't be read leaves the status alone.
        let body = response.text().await.unwrap_or_default();
        return Err(ChatError::Api {
            provider,
            status: status.as_u16(),
            message: provider_message(&body),
        });
    }

    read_stream(&mut response, provider, parse, on_progress).await
}

/// Test helpers shared by the providers' transcript tests.
#[cfg(test)]
pub(crate) mod replay {
    use super::*;

    /// What `on_progress` saw, owned.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum Seen {
        Thinking,
        Text(String),
    }

    pub(crate) fn text(text: &str) -> Seen {
        Seen::Text(text.to_owned())
    }

    /// A replay's outcome: the reply's text (or the error's message) and the progress.
    pub(crate) type Replayed = (Result<String, String>, Vec<Seen>);

    /// A recorded body, replayed in the chunks it's split into.
    struct Replay<'a>(std::slice::Iter<'a, &'a [u8]>);

    impl<'a> Chunks for Replay<'a> {
        type Chunk = &'a [u8];

        async fn next_chunk(&mut self) -> Result<Option<&'a [u8]>, reqwest::Error> {
            Ok(self.0.next().copied())
        }
    }

    /// Replays `chunks` through [`read_stream`] as `provider`'s, with `parse`.
    pub(crate) fn replay(provider: Provider, parse: Parse, chunks: &[&[u8]]) -> Replayed {
        let mut progress = Vec::new();
        let reply = pollster::block_on(read_stream(&mut Replay(chunks.iter()), provider, parse, |p| {
            progress.push(match p {
                Progress::Thinking => Seen::Thinking,
                Progress::Text(text) => Seen::Text(text.to_owned()),
            })
        }));
        (
            reply.map(|reply| reply.text).map_err(|error| error.to_string()),
            progress,
        )
    }

    /// The network splits a body anywhere: mid-line, and mid-character. Every split of each
    /// transcript, and a byte at a time, gives what the whole body gives.
    pub(crate) fn assert_split_anywhere_gives_the_same(
        provider: Provider,
        parse: Parse,
        transcripts: &[(&str, &[u8])],
    ) {
        for &(name, transcript) in transcripts {
            let whole = replay(provider, parse, &[transcript]);
            for at in 0..=transcript.len() {
                let (head, tail) = transcript.split_at(at);
                assert_eq!(
                    replay(provider, parse, &[head, tail]),
                    whole,
                    "{name} split at byte {at}"
                );
            }
            let bytes: Vec<&[u8]> = transcript.chunks(1).collect();
            assert_eq!(replay(provider, parse, &bytes), whole, "{name} a byte at a time");
        }
    }

    pub(crate) fn response(status: u16, body: &'static [u8]) -> reqwest::Response {
        http::Response::builder().status(status).body(body).unwrap().into()
    }
}
