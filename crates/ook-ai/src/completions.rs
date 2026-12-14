//! OpenAI's chat/completions (#244 decision 1): `https://api.openai.com/v1/chat/completions`, a
//! Bearer key, `reasoning_effort: "none"` and a streamed reply. Ported from ook-reader's
//! `src/ai/completions.rs` at `549b83d`.
//!
//! The HTTP call ([`Completions::stream`]) is split from what reads it: [`read_response`] checks
//! the status, then [`read_stream`] turns the body's chunks into progress and a reply. Tests replay
//! recorded transcripts (`tests/transcripts/openai/*.sse`) through both, so no test touches the
//! network. The only lines they can't reach are `stream`'s `send()` and the chunk loop over a live
//! socket: `just smoke` (`live_openai_streams_through_the_trait`, with `OPENAI_API_KEY`) covers
//! those by hand.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::sse::SseBuffer;
use crate::{ChatError, ChatProvider, Message, Progress, Reply, Role, api_error, http, non_empty_reply};

const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

#[derive(Debug, Serialize)]
struct CompletionRequest<'a> {
    model: &'a str,
    messages: Vec<CompletionMessage<'a>>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct CompletionMessage<'a> {
    role: &'static str,
    content: &'a str,
}

fn request_body<'a>(
    model: &'a str,
    messages: &'a [Message],
    reasoning_effort: Option<&'static str>,
) -> CompletionRequest<'a> {
    CompletionRequest {
        model,
        messages: messages.iter().map(CompletionMessage::from).collect(),
        stream: true,
        reasoning_effort,
    }
}

impl<'a> From<&'a Message> for CompletionMessage<'a> {
    fn from(message: &'a Message) -> Self {
        CompletionMessage {
            role: match message.role() {
                Role::User => "user",
                Role::Assistant => "assistant",
            },
            content: message.text(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CompletionChunk {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
}

#[derive(Debug, Default, Deserialize)]
struct Delta {
    content: Option<String>,
    refusal: Option<String>,
    reasoning_content: Option<String>,
}

/// What one `data:` payload means.
#[derive(Debug, PartialEq, Eq)]
enum Event {
    /// Reasoning with no text yet: "Thinking…".
    Thinking,
    /// A piece of the reply (its content, or else its refusal), never empty.
    Text(String),
    /// The role-only opener, the closing chunk, a usage chunk: nothing to show.
    Nothing,
    /// `[DONE]`: the reply is complete.
    Done,
}

fn event(payload: &str) -> Result<Event, serde_json::Error> {
    if payload == "[DONE]" {
        return Ok(Event::Done);
    }

    let chunk: CompletionChunk = serde_json::from_str(payload)?;
    let delta = chunk
        .choices
        .into_iter()
        .next()
        .map(|choice| choice.delta)
        .unwrap_or_default();
    let text = delta.content.or(delta.refusal).unwrap_or_default();
    let reasoning = delta.reasoning_content.unwrap_or_default();

    Ok(if !text.is_empty() {
        Event::Text(text)
    } else if !reasoning.is_empty() {
        Event::Thinking
    } else {
        Event::Nothing
    })
}

/// Where a reply's body comes from, a chunk at a time: the HTTP response, or a recorded transcript
/// in tests. A trait rather than a closure so the futures stay `Send` (slice 11 spawns them on
/// tokio): an `AsyncFnMut` borrowing the response made them "not general enough" (#258).
pub(crate) trait Chunks {
    type Chunk: AsRef<[u8]>;

    /// The body's next chunk, or `None` at its end.
    async fn next_chunk(&mut self) -> Result<Option<Self::Chunk>, ChatError>;
}

impl Chunks for reqwest::Response {
    type Chunk = bytes::Bytes;

    async fn next_chunk(&mut self) -> Result<Option<bytes::Bytes>, ChatError> {
        Ok(self.chunk().await?)
    }
}

/// Reads a streamed reply from its chunks, as they arrive. Each piece of text and each reasoning
/// chunk goes to `on_progress`. The reply ends at `[DONE]`, or with what came if the body ends
/// first.
pub(crate) async fn read_stream(
    chunks: &mut impl Chunks,
    mut on_progress: impl FnMut(Progress<'_>),
) -> Result<Reply, ChatError> {
    let mut sse = SseBuffer::default();
    let mut text = String::new();
    'stream: while let Some(chunk) = chunks.next_chunk().await? {
        for payload in sse.push(chunk.as_ref()) {
            match event(&payload)? {
                Event::Thinking => on_progress(Progress::Thinking),
                Event::Text(delta) => {
                    on_progress(Progress::Text(&delta));
                    text.push_str(&delta);
                }
                Event::Nothing => {}
                Event::Done => break 'stream,
            }
        }
    }

    non_empty_reply(text)
}

/// A response's reply: a non-2xx status is an [`ChatError::Api`] with the body the provider sent,
/// anything else is read as a stream.
async fn read_response(
    mut response: reqwest::Response,
    on_progress: impl FnMut(Progress<'_>),
) -> Result<Reply, ChatError> {
    let status = response.status();
    if !status.is_success() {
        return Err(api_error(status, response.text().await?));
    }

    read_stream(&mut response, on_progress).await
}

/// A chat/completions client for one model, with its key.
#[derive(Clone)]
pub struct Completions {
    /// Only OpenAI's today; a custom endpoint is on the cut list (#244 decision 1).
    base_url: &'static str,
    reasoning_effort: Option<&'static str>,
    key: Zeroizing<String>,
    model: String,
}

/// Never the key (ADR-0007).
impl std::fmt::Debug for Completions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Completions")
            .field("base_url", &self.base_url)
            .field("reasoning_effort", &self.reasoning_effort)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Completions {
    fn new(
        base_url: &'static str,
        reasoning_effort: Option<&'static str>,
        key: Zeroizing<String>,
        model: impl Into<String>,
    ) -> Self {
        Completions {
            base_url,
            reasoning_effort,
            key,
            model: model.into(),
        }
    }

    /// OpenAI's own endpoint, with reasoning off so a reply starts sooner (ook-reader's `8cf7672`).
    pub fn openai(key: impl Into<Zeroizing<String>>, model: impl Into<String>) -> Self {
        Completions::new(OPENAI_BASE_URL, Some("none"), key.into(), model)
    }

    pub(crate) fn request(&self, messages: &[Message]) -> reqwest::RequestBuilder {
        http()
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(self.key.as_str())
            .json(&request_body(&self.model, messages, self.reasoning_effort))
    }
}

impl ChatProvider for Completions {
    async fn stream(&self, messages: &[Message], on_progress: impl FnMut(Progress<'_>)) -> Result<Reply, ChatError> {
        let response = self.request(messages).send().await?;
        read_response(response, on_progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnyProvider;
    use serde_json::json;

    /// What `on_progress` saw, owned.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Seen {
        Thinking,
        Text(String),
    }

    fn seen(progress: Progress<'_>) -> Seen {
        match progress {
            Progress::Thinking => Seen::Thinking,
            Progress::Text(text) => Seen::Text(text.to_owned()),
        }
    }

    fn text(text: &str) -> Seen {
        Seen::Text(text.to_owned())
    }

    // Recorded streams, written from the chunks ook-reader's tests captured from the real API (its
    // `completions.rs` at `549b83d`). Bodies only: no request, no headers, no key.
    const PLAIN: &[u8] = include_bytes!("../tests/transcripts/openai/plain.sse");
    const REASONING: &[u8] = include_bytes!("../tests/transcripts/openai/reasoning.sse");
    const REFUSAL: &[u8] = include_bytes!("../tests/transcripts/openai/refusal.sse");
    const USAGE: &[u8] = include_bytes!("../tests/transcripts/openai/usage.sse");
    const EMPTY: &[u8] = include_bytes!("../tests/transcripts/openai/empty.sse");
    const CUT: &[u8] = include_bytes!("../tests/transcripts/openai/cut.sse");

    const TRANSCRIPTS: [(&str, &[u8]); 6] = [
        ("plain", PLAIN),
        ("reasoning", REASONING),
        ("refusal", REFUSAL),
        ("usage", USAGE),
        ("empty", EMPTY),
        ("cut", CUT),
    ];

    /// A replay's outcome: the reply's text (or the error's message) and the progress.
    type Replayed = (Result<String, String>, Vec<Seen>);

    /// A recorded body, replayed in the chunks it's split into.
    struct Replay<'a>(std::slice::Iter<'a, &'a [u8]>);

    impl<'a> Chunks for Replay<'a> {
        type Chunk = &'a [u8];

        async fn next_chunk(&mut self) -> Result<Option<&'a [u8]>, ChatError> {
            Ok(self.0.next().copied())
        }
    }

    /// Replays `chunks` through [`read_stream`].
    fn replay(chunks: &[&[u8]]) -> Replayed {
        let mut progress = Vec::new();
        let reply = pollster::block_on(read_stream(&mut Replay(chunks.iter()), |p| progress.push(seen(p))));
        (
            reply.map(|reply| reply.text).map_err(|error| error.to_string()),
            progress,
        )
    }

    #[test]
    fn replays_each_openai_transcript() {
        let empty = Err(ChatError::Empty.to_string());
        let cases: [(&str, &[u8], Replayed); 5] = [
            (
                "a plain reply, in pieces, through the opener and the closing chunk",
                PLAIN,
                (
                    Ok("Ankh-Morpork — Анк-Морпорк.".into()),
                    vec![text("Ankh-Morpork"), text(" — Анк-"), text("Морпорк.")],
                ),
            ),
            (
                "reasoning before the first word is thinking",
                REASONING,
                (
                    Ok("Ankh-Morpork.".into()),
                    vec![Seen::Thinking, Seen::Thinking, text("Ankh-Morpork.")],
                ),
            ),
            (
                "a refusal is shown as text",
                REFUSAL,
                (
                    Ok("I can't help with that.".into()),
                    vec![text("I can't help "), text("with that.")],
                ),
            ),
            (
                "a usage chunk has no choices and yields nothing",
                USAGE,
                (Ok("Ankh-Morpork.".into()), vec![text("Ankh-Morpork.")]),
            ),
            ("a stream with no text is an empty reply", EMPTY, (empty, vec![])),
        ];

        for (case, transcript, expected) in cases {
            assert_eq!(replay(&[transcript]), expected, "{case}");
        }
    }

    /// A body that ends without `[DONE]` keeps what arrived; the half line it cut is dropped. (A
    /// connection that fails mid-body is different: `chunk()` errors, and the reply is that error.)
    #[test]
    fn a_stream_cut_before_done_keeps_its_text() {
        assert_eq!(
            replay(&[CUT]),
            (Ok("Ankh-Morpork".into()), vec![text("Ankh-"), text("Morpork")])
        );
    }

    /// The network splits a body anywhere: mid-line, and mid-character (the plain reply's Cyrillic).
    #[test]
    fn a_transcript_split_anywhere_gives_the_same_reply() {
        for (name, transcript) in TRANSCRIPTS {
            let whole = replay(&[transcript]);
            for at in 0..=transcript.len() {
                let (head, tail) = transcript.split_at(at);
                assert_eq!(replay(&[head, tail]), whole, "{name} split at byte {at}");
            }
            let bytes: Vec<&[u8]> = transcript.chunks(1).collect();
            assert_eq!(replay(&bytes), whole, "{name} a byte at a time");
        }
    }

    /// `[DONE]` ends the reply: nothing after it is read.
    #[test]
    fn nothing_after_done_is_read() {
        let (reply, _) = replay(&[PLAIN, b"data: {not json\n\n"]);

        assert_eq!(reply, Ok("Ankh-Morpork — Анк-Морпорк.".into()));
    }

    #[test]
    fn a_payload_that_is_not_json_is_an_error() {
        let (reply, _) = replay(&[b"data: [DONE\n\n"]);

        assert!(
            reply.as_ref().is_err_and(|e| e.starts_with("could not read")),
            "{reply:?}"
        );
    }

    /// `null` content with nothing else, as the reasoning opener sends: neither text nor thinking.
    #[test]
    fn a_null_content_yields_nothing() {
        let payload = r#"{ "choices": [ { "index": 0, "delta": { "content": null } } ] }"#;

        assert_eq!(event(payload).unwrap(), Event::Nothing);
    }

    fn response(status: u16, body: &'static [u8]) -> reqwest::Response {
        http::Response::builder().status(status).body(body).unwrap().into()
    }

    /// The status check: a rejected request shows the provider's own message; only a success is
    /// read as a stream.
    #[test]
    fn only_a_success_status_is_read_as_a_stream() {
        let read = |response| pollster::block_on(read_response(response, |_| {}));

        let rejected = read(response(401, br#"{"error":{"code":"invalid_api_key"}}"#));
        assert!(
            matches!(&rejected, Err(ChatError::Api { status: 401, body }) if body.contains("invalid_api_key")),
            "{rejected:?}"
        );

        let streamed = read(response(200, PLAIN)).expect("the reply");
        assert_eq!(streamed.text, "Ankh-Morpork — Анк-Морпорк.");
    }

    #[test]
    fn the_conversation_becomes_chat_completions_messages() {
        let messages = [Message::user("Which city?"), Message::assistant("Ankh-Morpork")];

        let body = serde_json::to_value(request_body("gpt-6-luna", &messages, None)).unwrap();

        assert_eq!(
            body,
            json!({
                "model": "gpt-6-luna",
                "messages": [
                    { "role": "user",      "content": "Which city?" },
                    { "role": "assistant", "content": "Ankh-Morpork" },
                ],
                "stream": true
            })
        );
    }

    fn body(request: &reqwest::Request) -> serde_json::Value {
        serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap()
    }

    #[test]
    fn an_openai_request_posts_the_conversation_with_a_bearer_key_and_no_reasoning() {
        let openai = Completions::openai("openai-key".to_owned(), "gpt-6-luna");

        let request = openai.request(&[Message::user("Which city?")]).build().unwrap();

        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(request.url().as_str(), "https://api.openai.com/v1/chat/completions");
        assert_eq!(request.headers()["authorization"], "Bearer openai-key");
        assert!(
            request.headers()["authorization"].is_sensitive(),
            "kept out of reqwest's own Debug"
        );
        assert_eq!(
            body(&request),
            json!({
                "model": "gpt-6-luna",
                "messages": [ { "role": "user", "content": "Which city?" } ],
                "stream": true,
                "reasoning_effort": "none"
            })
        );
    }

    /// ADR-0007: a key never reaches a `Debug` output, the provider's or the chat's.
    #[test]
    fn debug_output_never_shows_the_key() {
        let openai = Completions::openai("sk-not-a-real-key".to_owned(), "gpt-6-luna");

        for shown in [
            format!("{openai:?}"),
            format!("{:?}", AnyProvider::Completions(openai.clone())),
        ] {
            assert!(shown.contains("gpt-6-luna"), "{shown}");
            assert!(!shown.contains("sk-not-a-real-key"), "{shown}");
        }
    }

    /// The real API, by hand: `OPENAI_API_KEY=… just smoke`. A few cents.
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "needs OPENAI_API_KEY and the network"]
    async fn live_openai_streams_through_the_trait() {
        let key = std::env::var("OPENAI_API_KEY").expect("set OPENAI_API_KEY to run this");
        let luna = Completions::openai(key, "gpt-6-luna");
        let messages = [Message::user("Count from one to twenty in words")];
        let mut pieces = Vec::new();

        let reply = ChatProvider::stream(&luna, &messages, |progress| {
            if let Progress::Text(delta) = progress {
                pieces.push(delta.to_owned());
            }
        })
        .await
        .unwrap();

        assert!(pieces.len() > 1, "{pieces:?}");
        assert_eq!(pieces.concat(), reply.text);
    }
}
