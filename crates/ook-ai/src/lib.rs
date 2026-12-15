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
//! and `src/chat/mod.rs` at `549b83d`. Of `src/chat/markdown.rs` only `safe_href` is ported
//! ([`links::safe_href`], #270): `rune_kit::Markdown` renders replies (#244 decision 8).

pub mod chat;
mod completions;
mod gemini;
pub mod links;
pub mod prompt;
#[cfg(feature = "testing")]
pub mod scripted;
mod sse;
mod stream;

use std::sync::LazyLock;
use std::time::Duration;

use ook_core::ai::{ChatModel, Provider};
use ook_core::secrets::{SecretError, SecretStore, api_key};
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

/// Why a reply didn't come, as one short line a reader can act on (#259, spec #264 decision 7):
/// the provider's own `error.message` when it sent one, else the status alone. Its `Display` is
/// what the chat shows. None of them carries the request, the key or a raw response body.
///
/// **Never logged** (ADR-0007): not a `ChatError`, its `Debug`, nor the message, passage or reply
/// it ends. A 401's message echoes a masked form of the key (`Incorrect API key provided:
/// sk-…abcd`), so it goes to the chat panel and nowhere else: no `log::` call, no panic, no probe.
#[derive(Debug)]
pub enum ChatError {
    /// The stream ended with no text.
    Empty { provider: Provider },
    /// The request never got an answer: the host couldn't be resolved or connected to, the
    /// connect timed out (`Timeouts::connect`), or the request couldn't be sent. A connection
    /// that was accepted but sent no headers within `Timeouts::idle_read` (60 s) lands here too:
    /// reqwest's read timeout runs while it waits for the response.
    Unreachable { provider: Provider, source: reqwest::Error },
    /// The connection failed after the reply began: a socket closed mid-body, or no byte came for
    /// `Timeouts::idle_read`.
    Dropped { provider: Provider, source: reqwest::Error },
    /// A non-2xx status, with the provider's own message if its body had one.
    Api {
        provider: Provider,
        status: u16,
        message: Option<String>,
    },
    /// An `error` payload in a stream that began with a 200 (OpenAI's and Gemini's).
    Stopped {
        provider: Provider,
        message: Option<String>,
    },
    /// A payload that wasn't the provider's JSON.
    Json {
        provider: Provider,
        source: serde_json::Error,
    },
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let said = |f: &mut std::fmt::Formatter<'_>, message: &Option<String>| match message {
            Some(message) => write!(f, ": {}", sentence(message)),
            None => f.write_str("."),
        };
        match self {
            ChatError::Empty { provider } => write!(f, "{} returned no answer.", provider.label()),
            ChatError::Unreachable { provider, .. } => write!(f, "Could not reach {}.", provider.label()),
            ChatError::Dropped { provider, .. } => {
                write!(f, "The connection to {} dropped.", provider.label())
            }
            ChatError::Api {
                provider,
                status,
                message,
            } => {
                write!(f, "{} rejected the request ({status})", provider.label())?;
                said(f, message)
            }
            ChatError::Stopped { provider, message } => {
                write!(f, "{} stopped the reply", provider.label())?;
                said(f, message)
            }
            ChatError::Json { provider, .. } => write!(f, "Could not read {}'s answer.", provider.label()),
        }
    }
}

impl std::error::Error for ChatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ChatError::Unreachable { source, .. } | ChatError::Dropped { source, .. } => Some(source),
            ChatError::Json { source, .. } => Some(source),
            ChatError::Empty { .. } | ChatError::Api { .. } | ChatError::Stopped { .. } => None,
        }
    }
}

/// How much of a provider's message the error line shows, so it stays one short line.
const MAX_MESSAGE_CHARS: usize = 300;

/// A provider's message as one line ending in a full stop, or cut at [`MAX_MESSAGE_CHARS`]
/// (on a char boundary) and ending in "…".
fn sentence(message: &str) -> String {
    let mut line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((cut, _)) = line.char_indices().nth(MAX_MESSAGE_CHARS) {
        line.truncate(cut);
        line.truncate(line.trim_end().len());
        line.push('…');
        return line;
    }
    if !line.ends_with(['.', '!', '?']) {
        line.push('.');
    }
    line
}

/// The `error` object OpenAI and Gemini both send, in a non-2xx body and as a mid-stream payload
/// (`{"error":{"message":…, …}}`). Only its message is kept.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct ErrorObject {
    message: Option<String>,
}

impl ErrorObject {
    /// Its message, if it has a non-blank one.
    pub(crate) fn message(self) -> Option<String> {
        self.message.filter(|m| !m.trim().is_empty())
    }
}

/// The `error.message` of an error body, or `None` if it has none or isn't JSON.
pub(crate) fn provider_message(body: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Body {
        error: ErrorObject,
    }
    serde_json::from_str::<Body>(body).ok()?.error.message()
}

/// How long the shared client waits (#259, spec #264 decision 8). No total-request timeout: a
/// long streamed reply is fine.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timeouts {
    /// To resolve the host and connect to it.
    pub(crate) connect: Duration,
    /// Between reads: for the response's headers, then between the body's chunks.
    pub(crate) idle_read: Duration,
}

impl Timeouts {
    // Revisit the 60 s if a reasoning setting is ever raised: nothing is sent while the model
    // reasons, so a long think would read as a dropped connection.
    pub(crate) const APP: Timeouts = Timeouts {
        connect: Duration::from_secs(10),
        idle_read: Duration::from_secs(60),
    };
}

/// The client builder with `timeouts`: [`http`]'s, and the tests' with short ones.
pub(crate) fn client(timeouts: Timeouts) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(timeouts.connect)
        .read_timeout(timeouts.idle_read)
}

/// One HTTP client for every provider, so connections are reused across messages.
fn http() -> &'static reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        client(Timeouts::APP)
            .build()
            .expect("a client with timeouts and rustls builds")
    });
    &CLIENT
}

fn non_empty_reply(provider: Provider, text: String) -> Result<Reply, ChatError> {
    if text.is_empty() {
        Err(ChatError::Empty { provider })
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

    /// Decision 8: a 10 s connect timeout, a 60 s idle read (reqwest 0.12's `read_timeout`, which
    /// resets after each read), and no total-request timeout, so a long streamed reply is fine.
    /// reqwest shows them only in `Debug`: the connect timeout in the builder's, the others in the
    /// client's. The loopback tests below show they act.
    #[test]
    fn the_client_has_its_timeouts_and_no_total_one() {
        let builder = format!("{:?}", client(Timeouts::APP));
        let shared = format!("{:?}", http());

        assert!(builder.contains("connect_timeout: 10s"), "{builder}");
        assert!(shared.contains("read_timeout: 60s"), "{shared}");
        // reqwest 0.12 prints a total timeout as `TotalTimeout: 300s`.
        assert!(!shared.contains("TotalTimeout"), "no total timeout: {shared}");
    }

    /// A long provider message is cut to one short line, on a char boundary, ending in "…".
    #[test]
    fn a_long_provider_message_is_cut() {
        let long = format!("{} tail", "Анк ".repeat(100));
        let shown = ChatError::Stopped {
            provider: Provider::Gemini,
            message: Some(long),
        }
        .to_string();

        let message = shown.strip_prefix("Gemini stopped the reply: ").expect("the prefix");
        assert_eq!(message.chars().count(), MAX_MESSAGE_CHARS, "{message}");
        assert!(message.ends_with("Анк…"), "{message}");
    }

    /// The loopback tests' client: [`client`] with the test's timeouts, no proxy from the
    /// environment, and a resolver that never answers for any host but a literal IP.
    ///
    /// **An exception to CODING_STANDARDS' "never call `sleep`, read the wall clock, use the real
    /// network"** (line 16): the timeouts are reqwest's own, on tokio's real timer, so these tests
    /// wait on it (50 ms each, injected, never the app's 10 s or 60 s) over a loopback socket in
    /// the test, never the internet. A 5 s guard turns a missing timeout into a failure, not a hang.
    mod loopback {
        use super::*;
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::sync::Arc;

        const SHORT: Duration = Duration::from_millis(50);
        /// Longer than the tests' guard: a timeout that never ends a test.
        const LONG: Duration = Duration::from_secs(30);
        /// Only the connect is short. reqwest's read timeout also runs while it waits for the
        /// response's headers, connecting included, so it's long here.
        pub(super) const SHORT_CONNECT: Timeouts = Timeouts {
            connect: SHORT,
            idle_read: LONG,
        };
        pub(super) const SHORT_IDLE_READ: Timeouts = Timeouts {
            connect: LONG,
            idle_read: SHORT,
        };
        /// No timeout can end the test: what ends it is the server's.
        pub(super) const NO_SHORT: Timeouts = Timeouts {
            connect: LONG,
            idle_read: LONG,
        };

        /// A host that never resolves, as a dead network's DNS: only the connect timeout ends it.
        struct Silent;

        impl reqwest::dns::Resolve for Silent {
            fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
                Box::pin(std::future::pending())
            }
        }

        pub(super) fn test_client(timeouts: Timeouts) -> reqwest::Client {
            client(timeouts)
                .no_proxy()
                .dns_resolver(Arc::new(Silent))
                .build()
                .expect("a test client")
        }

        /// What the server does after its response's headers and first chunk.
        #[derive(Clone, Copy)]
        pub(super) enum Then {
            /// Closes the socket mid-body (no last chunk).
            Close,
            /// Sends nothing more, holding the socket open until the client goes.
            Stall,
        }

        /// A one-request HTTP server on loopback: a 200 with a chunked body of `first`, then
        /// `then`. Returns its URL.
        pub(super) fn serve(first: &'static [u8], then: Then) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            let url = format!("http://{}/", listener.local_addr().expect("its address"));
            std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().expect("the client connects");
                read_request(&mut socket);
                let mut response = b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                    transfer-encoding: chunked\r\n\r\n"
                    .to_vec();
                response.extend(format!("{:x}\r\n", first.len()).bytes());
                response.extend(first);
                response.extend(b"\r\n");
                socket.write_all(&response).expect("the response");
                if let Then::Stall = then {
                    // Until the client hangs up.
                    let _ = socket.read(&mut [0; 1]);
                }
            });
            url
        }

        /// Reads a request's headers and its `content-length` body.
        fn read_request(socket: &mut TcpStream) {
            let mut seen = Vec::new();
            let mut byte = [0; 1];
            while !seen.ends_with(b"\r\n\r\n") {
                socket.read_exact(&mut byte).expect("the request's headers");
                seen.push(byte[0]);
            }
            let headers = String::from_utf8_lossy(&seen).to_ascii_lowercase();
            let length = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .map_or(0, |n| n.trim().parse().expect("a length"));
            socket.read_exact(&mut vec![0; length]).expect("the request's body");
        }
    }

    /// Runs `request` through `stream::send` as OpenAI's, guarded so a missing timeout fails
    /// rather than hangs. Returns the text pieces seen and the error shown.
    async fn send_openai(request: reqwest::RequestBuilder) -> (Vec<String>, String) {
        let mut pieces = Vec::new();
        let outcome = tokio::time::timeout(
            Duration::from_secs(5),
            stream::send(request, Provider::OpenAi, completions::event, |p| {
                if let Progress::Text(t) = p {
                    pieces.push(t.to_owned());
                }
            }),
        )
        .await
        .expect("the client's own timeout ends it first");
        (pieces, outcome.expect_err("no reply").to_string())
    }

    /// User story 26: an unreachable network fails in the connect timeout, as "Could not reach",
    /// not after the OS gives up.
    #[tokio::test(flavor = "current_thread")]
    async fn an_unreachable_host_fails_in_the_connect_timeout() {
        let request =
            loopback::test_client(loopback::SHORT_CONNECT).post("http://api.openai.invalid/v1/chat/completions");

        assert_eq!(
            send_openai(request).await,
            (vec![], "Could not reach OpenAI.".to_owned())
        );
    }

    /// A socket closed mid-body, and one that sends nothing for the idle-read timeout, are both
    /// "the connection dropped", after the text that came (decision 6 keeps it). The closed one
    /// runs with long timeouts, so only the close can end it.
    #[tokio::test(flavor = "current_thread")]
    async fn a_connection_failing_mid_body_is_dropped_after_its_text() {
        const FIRST: &[u8] = br#"data: {"choices":[{"delta":{"content":"Ankh-"}}]}

"#;
        for (then, timeouts) in [
            (loopback::Then::Close, loopback::NO_SHORT),
            (loopback::Then::Stall, loopback::SHORT_IDLE_READ),
        ] {
            let url = loopback::serve(FIRST, then);

            let shown = send_openai(loopback::test_client(timeouts).post(url)).await;

            assert_eq!(
                shown,
                (vec!["Ankh-".to_owned()], "The connection to OpenAI dropped.".to_owned())
            );
        }
    }
}
