//! Gemini's streamGenerateContent (#253): `…/v1beta/models/{model}:streamGenerateContent?alt=sse`,
//! the key in the `x-goog-api-key` header (never the URL, so it can't reach reqwest's error text,
//! which names the URL), thinking kept to `minimal` and a streamed reply. Ported from ook-reader's
//! `src/ai/gemini.rs` at `549b83d`; the models (`GeminiModel`) live in `ook_core::ai`.
//!
//! As with [`Completions`](crate::Completions), the HTTP call ([`Gemini::stream`]) is split from
//! what reads it (`stream::read_response`, `stream::read_stream`), and [`event`] reads one
//! payload. Tests replay recorded transcripts (`tests/transcripts/gemini/*.sse`). Gemini sends no
//! `[DONE]`: the reply ends with the body. The only lines no test reaches are `stream`'s `send()`
//! and the chunk loop over a live socket: `just smoke gemini`
//! (`live_gemini_streams_through_the_trait`, with `GEMINI_API_KEY`) covers those by hand.

use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use ook_core::ai::Provider;

use crate::stream::{Event, send};
use crate::{ChatError, ChatProvider, ErrorObject, Message, Progress, Reply, Role, http};

/// The header Gemini reads its key from.
const KEY_HEADER: &str = "x-goog-api-key";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerateRequest<'a> {
    contents: Vec<Content<'a>>,
    generation_config: GenerationConfig,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationConfig {
    thinking_config: ThinkingConfig,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ThinkingConfig {
    thinking_level: &'static str,
}

#[derive(Debug, Serialize)]
struct Content<'a> {
    role: &'static str,
    parts: Vec<Part<'a>>,
}

#[derive(Debug, Serialize)]
struct Part<'a> {
    text: &'a str,
}

/// The conversation as Gemini's `contents`, with thinking kept to a minimum so a reply starts
/// sooner (ook-reader's).
fn request_body(messages: &[Message]) -> GenerateRequest<'_> {
    GenerateRequest {
        contents: messages.iter().map(Content::from).collect(),
        generation_config: GenerationConfig {
            thinking_config: ThinkingConfig {
                thinking_level: "minimal",
            },
        },
    }
}

impl<'a> From<&'a Message> for Content<'a> {
    fn from(message: &'a Message) -> Self {
        Content {
            // Gemini names the assistant's turns `model`.
            role: match message.role() {
                Role::User => "user",
                Role::Assistant => "model",
            },
            parts: vec![Part { text: message.text() }],
        }
    }
}

#[derive(Debug, Deserialize)]
struct GenerateResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
    /// An error sent after the 200 (#259, from #263's review), with no `candidates`.
    error: Option<ErrorObject>,
}

#[derive(Debug, Deserialize)]
struct Candidate {
    #[serde(default)]
    content: ResponseContent,
}

#[derive(Debug, Default, Deserialize)]
struct ResponseContent {
    #[serde(default)]
    parts: Vec<ResponsePart>,
}

#[derive(Debug, Deserialize)]
struct ResponsePart {
    text: Option<String>,
}

/// The first candidate's text parts, joined.
fn text_of(response: GenerateResponse) -> String {
    response
        .candidates
        .into_iter()
        .next()
        .map(|candidate| {
            candidate
                .content
                .parts
                .into_iter()
                .filter_map(|part| part.text)
                .collect()
        })
        .unwrap_or_default()
}

/// What one streamGenerateContent payload means: its text, or nothing (a closing chunk with an
/// empty part, a blocked prompt, a candidate stopped with no content). ook-reader passed an empty
/// piece on as text; here it's nothing, as `Progress::Text` is never empty. Thought parts would be
/// joined as text too, harmless because `includeThoughts` is never sent. An `error` payload ends
/// the reply with Gemini's message.
pub(crate) fn event(payload: &str) -> Result<Event, serde_json::Error> {
    let mut response: GenerateResponse = serde_json::from_str(payload)?;
    if let Some(error) = response.error.take() {
        return Ok(Event::Error(error.message()));
    }
    let text = text_of(response);
    Ok(if text.is_empty() {
        Event::Nothing
    } else {
        Event::Text(text)
    })
}

fn endpoint(model: &str) -> String {
    format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse")
}

/// A Gemini client for one model, with its key.
#[derive(Clone)]
pub struct Gemini {
    key: Zeroizing<String>,
    model: String,
}

/// Never the key (ADR-0007).
impl std::fmt::Debug for Gemini {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gemini")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Gemini {
    pub fn new(key: impl Into<Zeroizing<String>>, model: impl Into<String>) -> Self {
        Gemini {
            key: key.into(),
            model: model.into(),
        }
    }

    pub(crate) fn request(&self, messages: &[Message]) -> reqwest::RequestBuilder {
        let request = http().post(endpoint(&self.model));
        // Sensitive, as reqwest's `bearer_auth` marks OpenAI's: kept out of reqwest's `Debug`. A
        // key that isn't a valid header value fails the same way unmarked: reqwest's error names
        // the header's parse failure, never the value.
        let request = match HeaderValue::from_str(&self.key) {
            Ok(mut key) => {
                key.set_sensitive(true);
                request.header(KEY_HEADER, key)
            }
            Err(_) => request.header(KEY_HEADER, self.key.as_str()),
        };
        request.json(&request_body(messages))
    }
}

impl ChatProvider for Gemini {
    async fn stream(&self, messages: &[Message], on_progress: impl FnMut(Progress<'_>)) -> Result<Reply, ChatError> {
        send(self.request(messages), Provider::Gemini, event, on_progress).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnyProvider;
    use crate::stream::read_response;
    use crate::stream::replay::{self, Replayed, response, text};
    use serde_json::json;

    // Recorded streams, written from the payloads ook-reader's tests captured from the real API
    // (its `gemini.rs` at `549b83d`). Bodies only: no request, no headers, no key. Gemini ends
    // each event with CRLFs.
    const PLAIN: &[u8] = include_bytes!("../tests/transcripts/gemini/plain.sse");
    const PARTS: &[u8] = include_bytes!("../tests/transcripts/gemini/parts.sse");
    const BLOCKED: &[u8] = include_bytes!("../tests/transcripts/gemini/blocked.sse");
    const SAFETY: &[u8] = include_bytes!("../tests/transcripts/gemini/safety.sse");
    const CUT: &[u8] = include_bytes!("../tests/transcripts/gemini/cut.sse");
    // Written to the shape Gemini sends after a 200 (`{"error":{…}}`, no `candidates`), #259.
    const ERROR: &[u8] = include_bytes!("../tests/transcripts/gemini/error.sse");

    const TRANSCRIPTS: [(&str, &[u8]); 6] = [
        ("plain", PLAIN),
        ("parts", PARTS),
        ("blocked", BLOCKED),
        ("safety", SAFETY),
        ("cut", CUT),
        ("error", ERROR),
    ];

    fn replay(chunks: &[&[u8]]) -> Replayed {
        replay::replay(Provider::Gemini, event, chunks)
    }

    fn text_of_payload(payload: &str) -> String {
        text_of(serde_json::from_str(payload).unwrap())
    }

    #[test]
    fn replays_each_gemini_transcript() {
        let empty = Err("Gemini returned no answer.".to_owned());
        let cases: [(&str, &[u8], Replayed); 5] = [
            (
                "a plain reply, in pieces, through the closing chunk's empty part and usage",
                PLAIN,
                (
                    Ok("Ankh-Morpork — Анк-Морпорк.".into()),
                    vec![text("Ankh-Morpork"), text(" — Анк-"), text("Морпорк.")],
                ),
            ),
            (
                "a chunk's text parts are one piece",
                PARTS,
                (Ok("Ankh-Morpork.".into()), vec![text("Ankh-Morpork"), text(".")]),
            ),
            ("a blocked prompt is an empty reply", BLOCKED, (empty, vec![])),
            (
                "a candidate stopped for safety keeps what came before it",
                SAFETY,
                (Ok("Ankh-".into()), vec![text("Ankh-")]),
            ),
            (
                "an error payload after some text ends the reply with Gemini's message, not as complete",
                ERROR,
                (
                    Err("Gemini stopped the reply: The model is overloaded. Please try again later.".into()),
                    vec![text("Ankh-")],
                ),
            ),
        ];

        for (case, transcript, expected) in cases {
            assert_eq!(replay(&[transcript]), expected, "{case}");
        }
    }

    /// A body cut mid-event keeps what arrived; the half line is dropped.
    #[test]
    fn a_gemini_stream_cut_mid_event_keeps_its_text() {
        assert_eq!(
            replay(&[CUT]),
            (Ok("Ankh-Morpork".into()), vec![text("Ankh-"), text("Morpork")])
        );
    }

    /// Mid-line, mid-CRLF and mid-character (the plain reply's Cyrillic).
    #[test]
    fn a_gemini_transcript_split_anywhere_gives_the_same_reply() {
        replay::assert_split_anywhere_gives_the_same(Provider::Gemini, event, &TRANSCRIPTS);
    }

    #[test]
    fn a_gemini_payload_that_is_not_json_is_an_error() {
        let (reply, _) = replay(&[b"data: {\"candidates\": [\r\n\r\n"]);

        assert!(
            reply.as_ref().is_err_and(|e| e == "Could not read Gemini's answer."),
            "{reply:?}"
        );
    }

    /// A rejected request is one line in Gemini's own words, never its JSON; only a success is
    /// read as a stream.
    #[test]
    fn a_gemini_rejection_shows_gemini_s_message() {
        let read = |response| pollster::block_on(read_response(response, Provider::Gemini, event, |_| {}));

        let rejected = read(response(
            400,
            br#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#,
        ));
        assert_eq!(
            rejected.unwrap_err().to_string(),
            "Gemini rejected the request (400): API key not valid. Please pass a valid API key."
        );

        let streamed = read(response(200, PLAIN)).expect("the reply");
        assert_eq!(streamed.text, "Ankh-Morpork — Анк-Морпорк.");
    }

    #[test]
    fn the_conversation_becomes_gemini_contents() {
        let messages = [Message::user("Which city?"), Message::assistant("Ankh-Morpork")];

        let body = serde_json::to_value(request_body(&messages)).unwrap();

        assert_eq!(
            body,
            json!({
                "contents": [
                    { "role": "user",  "parts": [{ "text": "Which city?" }] },
                    { "role": "model", "parts": [{ "text": "Ankh-Morpork" }] },
                ],
                "generationConfig": { "thinkingConfig": { "thinkingLevel": "minimal" } }
            })
        );
    }

    #[test]
    fn gemini_is_asked_to_think_minimally() {
        let body = serde_json::to_value(request_body(&[Message::user("Which city?")])).unwrap();

        assert_eq!(
            body["generationConfig"],
            json!({ "thinkingConfig": { "thinkingLevel": "minimal" } })
        );
    }

    #[test]
    fn an_assistant_turn_is_named_model_on_the_wire() {
        let body = serde_json::to_string(&request_body(&[Message::assistant("hi")])).unwrap();

        assert!(body.contains(r#""role":"model""#), "{body}");
        assert!(!body.contains("assistant"), "{body}");
    }

    #[test]
    fn a_captured_chunk_yields_its_text() {
        let payload = r#"{
            "candidates": [
                {
                    "content": { "role": "model", "parts": [ { "text": "Ankh-Morpork" } ] },
                    "finishReason": "STOP"
                }
            ],
            "usageMetadata": { "promptTokenCount": 9, "candidatesTokenCount": 3 }
        }"#;

        assert_eq!(text_of_payload(payload), "Ankh-Morpork");
        assert_eq!(event(payload).unwrap(), Event::Text("Ankh-Morpork".into()));
    }

    #[test]
    fn several_text_parts_are_joined() {
        let payload = r#"{ "candidates": [ { "content": { "parts": [
            { "text": "Ankh-" }, { "text": "Morpork" }
        ] } } ] }"#;

        assert_eq!(text_of_payload(payload), "Ankh-Morpork");
    }

    #[test]
    fn a_closing_chunk_with_no_text_yields_nothing() {
        let payload = r#"{ "candidates": [ { "content": { "role": "model", "parts": [
            { "text": "" }
        ] }, "finishReason": "STOP" } ], "usageMetadata": { "promptTokenCount": 9 } }"#;

        assert_eq!(text_of_payload(payload), "");
        assert_eq!(event(payload).unwrap(), Event::Nothing);
    }

    #[test]
    fn a_blocked_prompt_has_no_candidates_and_yields_nothing() {
        let payload = r#"{ "promptFeedback": { "blockReason": "SAFETY" } }"#;

        assert_eq!(text_of_payload(payload), "");
    }

    #[test]
    fn a_candidate_with_no_text_part_yields_nothing() {
        let payload = r#"{ "candidates": [ { "content": { "parts": [ {} ] } } ] }"#;

        assert_eq!(text_of_payload(payload), "");
    }

    #[test]
    fn a_candidate_stopped_for_safety_has_no_content_and_yields_nothing() {
        let payload = r#"{ "candidates": [ { "finishReason": "SAFETY" } ] }"#;

        assert_eq!(text_of_payload(payload), "");
    }

    #[test]
    fn the_endpoint_asks_for_server_sent_events() {
        assert_eq!(
            endpoint("gemini-3.5-flash-lite"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse"
        );
    }

    #[test]
    fn a_chosen_model_reaches_the_endpoint() {
        let gemini = Gemini::new("key".to_owned(), "gemini-3.5-flash");

        assert_eq!(
            endpoint(&gemini.model),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash:streamGenerateContent?alt=sse"
        );
    }

    fn body(request: &reqwest::Request) -> serde_json::Value {
        serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap()
    }

    /// The key goes in the `x-goog-api-key` header, marked sensitive, and never in the URL: a
    /// reqwest error names the URL, and so would a log of one (ADR-0007).
    #[test]
    fn a_gemini_request_posts_the_conversation_with_its_key_in_a_header() {
        let gemini = Gemini::new("AIza-not-a-real-key".to_owned(), "gemini-3.5-flash-lite");

        let request = gemini.request(&[Message::user("Which city?")]).build().unwrap();

        assert_eq!(request.method(), reqwest::Method::POST);
        assert_eq!(
            request.url().as_str(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse"
        );
        assert_eq!(request.headers()[KEY_HEADER], "AIza-not-a-real-key");
        assert!(
            request.headers()[KEY_HEADER].is_sensitive(),
            "kept out of reqwest's own Debug"
        );
        assert!(!format!("{request:?}").contains("AIza-not-a-real-key"));
        assert_eq!(body(&request)["contents"][0]["parts"][0]["text"], "Which city?");
    }

    /// A key that can't be a header value (a pasted line break inside it) fails the request
    /// without its text in the error.
    #[test]
    fn a_key_that_is_not_a_header_value_never_shows_in_the_error() {
        let gemini = Gemini::new("AIza-not\na-real-key".to_owned(), "gemini-3.5-flash-lite");

        let error = gemini.request(&[Message::user("Hi")]).build().unwrap_err();

        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("AIza-not"), "{shown}");
        assert!(!shown.contains("a-real-key"), "{shown}");
    }

    /// ADR-0007: a key never reaches a `Debug` output, the provider's or the chat's.
    #[test]
    fn gemini_debug_output_never_shows_the_key() {
        let gemini = Gemini::new("AIza-not-a-real-key".to_owned(), "gemini-3.5-flash");

        for shown in [
            format!("{gemini:?}"),
            format!("{:?}", AnyProvider::Gemini(gemini.clone())),
        ] {
            assert!(shown.contains("gemini-3.5-flash"), "{shown}");
            assert!(!shown.contains("AIza-not-a-real-key"), "{shown}");
        }
    }

    /// The real API, by hand: `GEMINI_API_KEY=… just smoke gemini`. Under a cent.
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "needs GEMINI_API_KEY and the network"]
    async fn live_gemini_streams_through_the_trait() {
        let key = std::env::var("GEMINI_API_KEY").expect("set GEMINI_API_KEY to run this");
        let gemini = Gemini::new(key, "gemini-3.5-flash-lite");
        let messages = [Message::user("Count from one to twenty in words")];
        let mut pieces = Vec::new();

        let reply = ChatProvider::stream(&gemini, &messages, |progress| {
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
