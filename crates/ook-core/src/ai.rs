//! The AI vocabulary the library, the keychain and Settings share (slice 10, #244): the
//! **providers**, the **chat models** they offer, and the default prompt template. Library data,
//! not wire formats: `ook-ai` (ticket 3) holds the HTTP clients and builds on these.
//!
//! Ported from ook-reader's `src/ai/mod.rs` and `src/ai/prompt.rs` at `549b83d`. The slugs and
//! model ids are ook-reader's, so slice 12's import maps its `chat_model` rows one to one (#11).

/// The AI service a [`ChatModel`] belongs to, each with its own API key (GLOSSARY **Provider**).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    OpenAi,
    Gemini,
}

impl Provider {
    /// Every provider, in the order Settings › AI lists their groups: OpenAI first, the default's
    /// (decision 2 on #244; ook-reader listed Gemini first).
    pub const ALL: [Provider; 2] = [Provider::OpenAi, Provider::Gemini];

    /// Its name as the reader sees it.
    pub fn label(self) -> &'static str {
        match self {
            Provider::OpenAi => "OpenAI",
            Provider::Gemini => "Gemini",
        }
    }

    /// Its name in storage (the `chat_model` row's `provider`, ook-reader's): never changes.
    pub fn slug(self) -> &'static str {
        match self {
            Provider::OpenAi => "openai",
            Provider::Gemini => "gemini",
        }
    }

    /// The provider stored as `slug`, or `None` for one this build doesn't know (ook-reader's
    /// removed `opencode-zen`, say).
    pub fn from_slug(slug: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|provider| provider.slug() == slug)
    }
}

/// Gemini's models, in the picker's order (ook-reader's `ai/gemini.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GeminiModel {
    FlashLite,
    Flash,
}

impl GeminiModel {
    pub const ALL: [GeminiModel; 2] = [GeminiModel::FlashLite, GeminiModel::Flash];

    /// Its id in Gemini's API and in the `chat_model` row: never changes.
    pub fn api_name(self) -> &'static str {
        match self {
            GeminiModel::FlashLite => "gemini-3.5-flash-lite",
            GeminiModel::Flash => "gemini-3.5-flash",
        }
    }
}

/// The model a chat talks to: a provider and its model id (GLOSSARY **Chat model**).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatModel {
    pub provider: Provider,
    pub id: String,
}

impl ChatModel {
    /// OpenAI's `gpt-6-luna`, ook-reader's only OpenAI model.
    pub fn luna() -> ChatModel {
        ChatModel {
            provider: Provider::OpenAi,
            id: "gpt-6-luna".to_owned(),
        }
    }

    /// One of Gemini's models.
    pub fn gemini(model: GeminiModel) -> ChatModel {
        ChatModel {
            provider: Provider::Gemini,
            id: model.api_name().to_owned(),
        }
    }

    /// `<provider slug>/<id>`: one string naming the model across providers.
    pub fn key(&self) -> String {
        format!("{}/{}", self.provider.slug(), self.id)
    }
}

/// OpenAI's model is the default (decision 2 on #244; ook-reader defaulted to Gemini Flash Lite).
impl Default for ChatModel {
    fn default() -> ChatModel {
        ChatModel::luna()
    }
}

/// The models a chat can pick from, in the picker's order: Luna, the default, then Gemini's
/// (decision 2 on #244; ook-reader listed Gemini's first).
pub fn chat_models() -> Vec<ChatModel> {
    std::iter::once(ChatModel::luna())
        .chain(GeminiModel::ALL.map(ChatModel::gemini))
        .collect()
}

/// The longest **passage** a question sends, in characters (ook-reader's).
pub const MAX_PASSAGE_CHARS: usize = 4_000;

/// The global prompt template until the reader edits it: ook-reader's Ukrainian default, byte for
/// byte, so questions come out as they always have.
pub const DEFAULT_PROMPT_TEMPLATE: &str = "Я читаю *{title}*
Автор: {author}
Розділ: {chapter}

Переклади та поясни наступний текст українською загалом та окремі слова або словосполучення, сталі вирази тощо

{selection}
";

#[cfg(test)]
mod tests {
    use super::*;

    /// The slugs are stored (`chat_model.provider`) and slice 12 imports ook-reader's rows: each
    /// is ook-reader's, and reads back as its provider.
    #[test]
    fn each_provider_has_a_stable_storage_slug() {
        assert_eq!(Provider::OpenAi.slug(), "openai");
        assert_eq!(Provider::Gemini.slug(), "gemini");
        for provider in Provider::ALL {
            assert_eq!(Provider::from_slug(provider.slug()), Some(provider));
        }
        assert_eq!(Provider::from_slug("opencode-zen"), None, "the removed provider");
    }

    /// ook-reader's, with OpenAI first (decision 2 on #244).
    #[test]
    fn each_provider_has_a_reader_facing_label() {
        assert_eq!(Provider::ALL.map(Provider::label), ["OpenAI", "Gemini"]);
    }

    #[test]
    fn a_chat_model_key_names_its_provider_and_id() {
        assert_eq!(ChatModel::luna().key(), "openai/gpt-6-luna");
        assert_eq!(ChatModel::gemini(GeminiModel::Flash).key(), "gemini/gemini-3.5-flash");
    }

    /// Ported from ook-reader's `ai/gemini.rs`: the ids are stored, and slice 12 imports them.
    #[test]
    fn each_choice_names_its_stable_gemini_model() {
        assert_eq!(GeminiModel::FlashLite.api_name(), "gemini-3.5-flash-lite");
        assert_eq!(GeminiModel::Flash.api_name(), "gemini-3.5-flash");
    }

    /// Ported from ook-reader's `ai/mod.rs`.
    #[test]
    fn a_gemini_chat_model_uses_the_api_name() {
        assert_eq!(
            ChatModel::gemini(GeminiModel::Flash),
            ChatModel {
                provider: Provider::Gemini,
                id: "gemini-3.5-flash".to_owned(),
            }
        );
    }

    /// Decision 2: OpenAI's model is the default, and the catalogue offers it.
    #[test]
    fn the_default_chat_model_is_luna() {
        assert_eq!(ChatModel::default(), ChatModel::luna());
        assert!(chat_models().contains(&ChatModel::default()));
    }

    /// ook-reader's `the_chat_offers_every_gemini_model_then_luna`, reordered: the picker's
    /// catalogue starts with the default (decision 2 on #244, the user's order).
    #[test]
    fn the_catalogue_offers_luna_then_gemini_flash_lite_then_flash() {
        assert_eq!(
            chat_models(),
            [
                ChatModel::luna(),
                ChatModel::gemini(GeminiModel::FlashLite),
                ChatModel::gemini(GeminiModel::Flash),
            ]
        );
    }

    /// The default template, against the string copied from ook-reader's `src/ai/prompt.rs` at
    /// `549b83d` (escaped here, so an editor's whitespace change to the constant shows).
    #[test]
    fn default_template_is_ook_readers_word_for_word() {
        assert_eq!(
            DEFAULT_PROMPT_TEMPLATE,
            "Я читаю *{title}*\nАвтор: {author}\nРозділ: {chapter}\n\nПереклади та поясни наступний \
             текст українською загалом та окремі слова або словосполучення, сталі вирази тощо\n\n\
             {selection}\n"
        );
    }
}
