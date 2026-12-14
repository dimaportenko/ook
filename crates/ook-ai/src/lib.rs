//! The chat's side of the AI (slice 10, #247, #253): the wire formats of OpenAI's
//! chat/completions ([`Completions`]) and Gemini's streamGenerateContent ([`Gemini`]), the [`ChatProvider`] trait every provider streams
//! through, which provider a chat model needs ([`provider_for`]), the question a passage becomes
//! ([`prompt::render`]) and the chat's state ([`chat::Conversation`]). Rune-free: `ook-ui` links it (slice 11, #266) and streams
//! its replies on a tokio runtime of its own.
//!
//! The library data these build on (`Provider`, `ChatModel`, the default template) lives in
//! `ook_core::ai`, and the keys in `ook_core::secrets` (ADR-0007).
//!
//! Ported from ook-reader's `src/ai/{mod,sse,completions,gemini,prompt}.rs`, `src/ai_client/mod.rs`
//! and `src/chat/mod.rs` at `549b83d`. Not ported: `src/chat/markdown.rs` (`rune_kit::Markdown`
//! renders replies, #244 decision 8).

pub mod chat;
mod completions;
mod gemini;
pub mod prompt;
#[cfg(feature = "testing")]
pub mod scripted;
mod sse;
mod stream;

use std::sync::LazyLock;

use ook_core::ai::{ChatModel, Provider};
use ook_core::secrets::{SecretError, SecretStore, api_key};
use reqwest::StatusCode;
use zeroize::Zeroizing;

pub use completions::Completions;
pub use gemini::Gemini;

/// Who said a [`Message`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// One turn of a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    role: Role,
    text: String,
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Message {
            role: Role::User,
            text: text.into(),
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Message {
            role: Role::Assistant,
            text: text.into(),
        }
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// What a provider reports while a reply streams in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress<'a> {
    /// The model is reasoning and has written no text yet: the chat shows "Thinking…".
    Thinking,
    /// The next piece of the reply's text, never empty.
    Text(&'a str),
}

/// A whole reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
}

/// Why a reply didn't come. None of them carries the request, so none carries the key.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    #[error("the provider returned no answer")]
    Empty,
    #[error("could not reach the provider: {0}")]
    Http(#[from] reqwest::Error),
    /// A non-2xx status, with the response's body (the provider's own message).
    #[error("the provider rejected the request ({status}): {body}")]
    Api { status: u16, body: String },
    #[error("could not read the provider's answer: {0}")]
    Json(#[from] serde_json::Error),
}

/// One HTTP client for every provider, so connections are reused across turns.
fn http() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);
    &CLIENT
}

fn api_error(status: StatusCode, body: String) -> ChatError {
    ChatError::Api {
        status: status.as_u16(),
        body,
    }
}

fn non_empty_reply(text: String) -> Result<Reply, ChatError> {
    if text.is_empty() {
        Err(ChatError::Empty)
    } else {
        Ok(Reply { text })
    }
}

/// A model service a chat streams its replies from.
// `async fn`: the trait promises no `Send`, but each concrete impl's future is `Send` when its
// `on_progress` is, so the chat spawns `AnyProvider::stream` on tokio (guarded by
// `a_provider_s_stream_can_be_spawned`).
#[allow(async_fn_in_trait)]
pub trait ChatProvider {
    /// Sends the conversation and streams the reply, reporting each piece to `on_progress`. The
    /// HTTP providers must be polled inside a tokio runtime: reqwest panics with "no reactor
    /// running" outside one.
    async fn stream(&self, messages: &[Message], on_progress: impl FnMut(Progress<'_>)) -> Result<Reply, ChatError>;
}

/// Every provider the chat can talk to.
#[derive(Clone, Debug)]
pub enum AnyProvider {
    Completions(Completions),
    Gemini(Gemini),
    /// Tests only (`testing`): a recorded transcript, replayed as the test releases it.
    #[cfg(feature = "testing")]
    Scripted(scripted::Scripted),
}

impl ChatProvider for AnyProvider {
    async fn stream(&self, messages: &[Message], on_progress: impl FnMut(Progress<'_>)) -> Result<Reply, ChatError> {
        match self {
            AnyProvider::Completions(client) => client.stream(messages, on_progress).await,
            AnyProvider::Gemini(gemini) => gemini.stream(messages, on_progress).await,
            #[cfg(feature = "testing")]
            AnyProvider::Scripted(script) => script.stream(messages, on_progress).await,
        }
    }
}

/// The provider `model` talks through, built with its provider's key from `store`, or `None` when
/// no key is kept for it. The store may block (a keychain), so call it off the UI thread.
pub fn provider_for(store: &dyn SecretStore, model: &ChatModel) -> Result<Option<AnyProvider>, SecretError> {
    Ok(api_key::get(store, model.provider)?.map(|key| {
        let key = Zeroizing::new(key);
        match model.provider {
            Provider::OpenAi => AnyProvider::Completions(Completions::openai(key, &model.id)),
            Provider::Gemini => AnyProvider::Gemini(Gemini::new(key, &model.id)),
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ook_core::ai::GeminiModel;
    use ook_core::secrets::Memory;
    use std::cell::RefCell;

    struct Fake {
        reply: &'static str,
        seen: RefCell<Vec<Message>>,
    }

    impl ChatProvider for Fake {
        async fn stream(
            &self,
            messages: &[Message],
            mut on_progress: impl FnMut(Progress<'_>),
        ) -> Result<Reply, ChatError> {
            self.seen.borrow_mut().extend_from_slice(messages);
            for word in self.reply.split_inclusive(' ') {
                on_progress(Progress::Text(word));
            }
            Ok(Reply {
                text: self.reply.to_string(),
            })
        }
    }

    /// The trait's contract slice 11's fake provider and chat build on: the pieces add up to the
    /// reply, and the provider sees the conversation.
    #[test]
    fn a_provider_streams_its_answer_in_pieces() {
        let fake = Fake {
            reply: "Ankh-Morpork on the Ankh",
            seen: RefCell::new(Vec::new()),
        };
        let question = Message::user("Which city?");
        let mut pieces = Vec::new();

        let reply = pollster::block_on(fake.stream(std::slice::from_ref(&question), |progress| {
            if let Progress::Text(delta) = progress {
                pieces.push(delta.to_owned());
            }
        }))
        .unwrap();

        assert_eq!(pieces, ["Ankh-Morpork ", "on ", "the ", "Ankh"]);
        assert_eq!(pieces.concat(), reply.text, "the pieces add up to the reply");
        assert_eq!(fake.seen.borrow().as_slice(), &[question]);
    }

    /// Slice 11 runs a reply on tokio (`tokio::spawn`) and Stop aborts it, so a provider's stream
    /// must be a `Send + 'static` task. Checked when the tests compile; nothing runs.
    #[test]
    fn a_provider_s_stream_can_be_spawned() {
        fn spawnable(_: impl Future<Output = Result<Reply, ChatError>> + Send + 'static) {}
        let openai = Completions::openai("key".to_owned(), "gpt-6-luna");
        let gemini = Gemini::new("key".to_owned(), "gemini-3.5-flash-lite");
        let messages = vec![Message::user("Which city?")];

        spawnable({
            let (openai, messages) = (openai.clone(), messages.clone());
            async move { openai.stream(&messages, |_| {}).await }
        });
        spawnable({
            let (gemini, messages) = (gemini.clone(), messages.clone());
            async move { gemini.stream(&messages, |_| {}).await }
        });
        for any in [AnyProvider::Completions(openai), AnyProvider::Gemini(gemini)] {
            let messages = messages.clone();
            spawnable(async move { any.stream(&messages, |_| {}).await });
        }
    }

    /// Ported whole from ook-reader's `ai_client`: no key, no provider; each provider's saved key
    /// builds its own, and unlocks only its own; forgetting one leaves the other.
    #[test]
    fn the_chosen_model_needs_its_own_provider_s_key() {
        let store = Memory::default();
        let gemini = ChatModel::gemini(GeminiModel::Flash);
        let luna = ChatModel::luna();
        let client = |model: &ChatModel| provider_for(&store, model).expect("read the key");

        assert!(client(&gemini).is_none());
        assert!(client(&luna).is_none());

        api_key::save(&store, Provider::OpenAi, "openai").expect("save the OpenAI key");
        assert!(matches!(client(&luna), Some(AnyProvider::Completions(_))));
        assert!(client(&gemini).is_none(), "an OpenAI key doesn't unlock Gemini");

        api_key::save(&store, Provider::Gemini, "gemini").expect("save the Gemini key");
        assert!(matches!(client(&gemini), Some(AnyProvider::Gemini(_))));

        api_key::forget(&store, Provider::OpenAi).expect("forget the OpenAI key");
        assert!(client(&luna).is_none());
        assert!(client(&gemini).is_some(), "forgetting OpenAI keeps Gemini");
    }

    #[test]
    fn luna_posts_to_openai_s_host_with_its_key() {
        let store = Memory::default();
        api_key::save(&store, Provider::OpenAi, " openai\n").expect("save the OpenAI key");

        let request = match provider_for(&store, &ChatModel::luna()).expect("read the key") {
            Some(AnyProvider::Completions(client)) => client
                .request(&[Message::user("Hi")])
                .build()
                .expect("build the request"),
            _ => panic!("Luna builds no chat/completions client"),
        };

        assert_eq!(request.url().as_str(), "https://api.openai.com/v1/chat/completions");
        assert_eq!(request.headers()["authorization"], "Bearer openai");
    }

    /// A Gemini pick builds a Gemini client for that model, with Gemini's own key, trimmed.
    #[test]
    fn a_gemini_model_posts_to_gemini_s_host_with_its_key() {
        let store = Memory::default();
        api_key::save(&store, Provider::OpenAi, "openai").expect("save the OpenAI key");
        api_key::save(&store, Provider::Gemini, " gemini\n").expect("save the Gemini key");

        let flash = ChatModel::gemini(GeminiModel::Flash);
        let request = match provider_for(&store, &flash).expect("read the key") {
            Some(AnyProvider::Gemini(gemini)) => gemini
                .request(&[Message::user("Hi")])
                .build()
                .expect("build the request"),
            _ => panic!("Flash builds no Gemini client"),
        };

        assert_eq!(
            request.url().as_str(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash:streamGenerateContent?alt=sse"
        );
        assert_eq!(request.headers()["x-goog-api-key"], "gemini");
    }
}
