//! OpenAI's chat/completions (#244 decision 1): `https://api.openai.com/v1/chat/completions`, a
//! Bearer key, `reasoning_effort: "none"` and a streamed reply. Ported from ook-reader's
//! `src/ai/completions.rs` at `549b83d`.
//!
//! The HTTP call ([`Completions::stream`], through `stream::send`) is split from what reads it:
//! `stream::read_response` checks the status, then `stream::read_stream` turns the body's chunks
//! into progress and a reply, each payload read by [`event`]. Tests replay recorded transcripts
//! (`tests/transcripts/openai/*.sse`) through both, so no test touches the network. The only lines
//! they can't reach are `stream`'s `send()` and the chunk loop over a live socket: `just smoke
//! openai` (`live_openai_streams_through_the_trait`, with `OPENAI_API_KEY`) covers those by hand.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use ook_core::ai::Provider;

use crate::stream::{Event, send};
use crate::{ChatError, ChatProvider, ErrorObject, Message, Progress, Reply, Role, http};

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
    /// An error sent after the 200 (#259), with no `choices`.
    error: Option<ErrorObject>,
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

/// What one chat/completions payload means: its content, or else its refusal, is text; reasoning
/// with no text is thinking; the role-only opener, the closing chunk and a usage chunk are nothing;
/// `[DONE]` ends the reply, and an `error` payload ends it with OpenAI's message.
pub(crate) fn event(payload: &str) -> Result<Event, serde_json::Error> {
    if payload == "[DONE]" {
        return Ok(Event::Done);
    }

    let chunk: CompletionChunk = serde_json::from_str(payload)?;
    if let Some(error) = chunk.error {
        return Ok(Event::Error(error.message()));
    }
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
        send(self.request(messages), Provider::OpenAi, event, on_progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnyProvider;
    use crate::stream::read_response;
    use crate::stream::replay::{self, Replayed, Seen, response, text};
    use serde_json::json;

    // Recorded streams, written from the chunks ook-reader's tests captured from the real API (its
    // `completions.rs` at `549b83d`). Bodies only: no request, no headers, no key.
    const PLAIN: &[u8] = include_bytes!("../tests/transcripts/openai/plain.sse");
    const REASONING: &[u8] = include_bytes!("../tests/transcripts/openai/reasoning.sse");
    const REFUSAL: &[u8] = include_bytes!("../tests/transcripts/openai/refusal.sse");
    const USAGE: &[u8] = include_bytes!("../tests/transcripts/openai/usage.sse");
    const EMPTY: &[u8] = include_bytes!("../tests/transcripts/openai/empty.sse");
    const CUT: &[u8] = include_bytes!("../tests/transcripts/openai/cut.sse");
    // Written to the shape OpenAI sends after a 200 (`{"error":{…}}`, no `choices`), #259.
    const ERROR: &[u8] = include_bytes!("../tests/transcripts/openai/error.sse");

    const TRANSCRIPTS: [(&str, &[u8]); 7] = [
        ("plain", PLAIN),
        ("reasoning", REASONING),
        ("refusal", REFUSAL),
        ("usage", USAGE),
        ("empty", EMPTY),
        ("cut", CUT),
        ("error", ERROR),
    ];

    fn replay(chunks: &[&[u8]]) -> Replayed {
        replay::replay(Provider::OpenAi, event, chunks)
    }

    #[test]
    fn replays_each_openai_transcript() {
        let empty = Err("OpenAI returned no answer.".to_owned());
        let cases: [(&str, &[u8], Replayed); 6] = [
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
            (
                "an error payload after some text ends the reply with OpenAI's message",
                ERROR,
                (
                    Err(
                        "OpenAI stopped the reply: The server had an error while processing your \
                         request. Sorry about that!"
                            .into(),
                    ),
                    vec![text("Ankh-")],
                ),
            ),
        ];

        for (case, transcript, expected) in cases {
            assert_eq!(replay(&[transcript]), expected, "{case}");
        }
    }

    /// A body that ends without `[DONE]` keeps what arrived; the half line it cut is dropped. (A
    /// connection that fails mid-body is different: `chunk()` errors, and the reply is
    /// [`ChatError::Dropped`].)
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
        replay::assert_split_anywhere_gives_the_same(Provider::OpenAi, event, &TRANSCRIPTS);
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
            reply.as_ref().is_err_and(|e| e == "Could not read OpenAI's answer."),
            "{reply:?}"
        );
    }

    /// `null` content with nothing else, as the reasoning opener sends: neither text nor thinking.
    #[test]
    fn a_null_content_yields_nothing() {
        let payload = r#"{ "choices": [ { "index": 0, "delta": { "content": null } } ] }"#;

        assert_eq!(event(payload).unwrap(), Event::Nothing);
    }

    /// The status check: only a success is read as a stream. A rejected request is one line in
    /// OpenAI's own words (decision 7), never its JSON body; a body with no message leaves the
    /// status alone.
    #[test]
    fn the_api_error_shows_the_provider_s_message_not_the_body() {
        let read = |response| pollster::block_on(read_response(response, Provider::OpenAi, event, |_| {}));

        let rejected = read(response(
            401,
            br#"{"error":{"message":"Incorrect API key provided: sk-...abcd. You can find your API key at https://platform.openai.com/account/api-keys.","type":"invalid_request_error","code":"invalid_api_key"}}"#,
        ))
        .unwrap_err();
        let shown = rejected.to_string();
        assert_eq!(
            shown,
            "OpenAI rejected the request (401): Incorrect API key provided: sk-...abcd. You can find \
             your API key at https://platform.openai.com/account/api-keys."
        );
        assert!(
            !format!("{rejected:?}").contains("invalid_api_key"),
            "no raw body, in Debug either"
        );

        let streamed = read(response(200, PLAIN)).expect("the reply");
        assert_eq!(streamed.text, "Ankh-Morpork — Анк-Морпорк.");
    }

    #[test]
    fn an_unparsable_error_body_shows_the_status_only() {
        let read = |body| {
            pollster::block_on(read_response(response(502, body), Provider::OpenAi, event, |_| {}))
                .unwrap_err()
                .to_string()
        };

        for body in [&b"<html>Bad gateway</html>"[..], br#"{"error":{"message":"  "}}"#, b""] {
            assert_eq!(read(body), "OpenAI rejected the request (502).", "{body:?}");
        }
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
