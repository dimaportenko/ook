//! The AI vocabulary the library, the keychain and Settings share (slice 10, #244): the
//! **providers**, the **chat models** they offer, and the default prompt template. Library data,
//! not wire formats: `ook-ai` (ticket 3) holds the HTTP clients and builds on these.
//!
//! Ported from ook-reader's `src/ai/mod.rs` and `src/ai/prompt.rs` at `549b83d`. The slugs and
//! model ids are ook-reader's, so slice 12's import maps its `chat_model` rows one to one (#11).

/// The AI service a [`ChatModel`] belongs to, each with its own API key (GLOSSARY **Provider**).
/// Gemini comes back in ticket 8 (#253).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    OpenAi,
}

impl Provider {
    /// Every provider, in the order Settings › AI lists their groups.
    pub const ALL: [Provider; 1] = [Provider::OpenAi];

    /// Its name as the reader sees it.
    pub fn label(self) -> &'static str {
        match self {
            Provider::OpenAi => "OpenAI",
        }
    }

    /// Its name in storage (the `chat_model` row's `provider`, ook-reader's): never changes.
    pub fn slug(self) -> &'static str {
        match self {
            Provider::OpenAi => "openai",
        }
    }

    /// The provider stored as `slug`, or `None` for one this build doesn't know (ook-reader's
    /// removed `opencode-zen`, say).
    pub fn from_slug(slug: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|provider| provider.slug() == slug)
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

/// The models a chat can pick from, in the picker's order. Ticket 8 adds Gemini's after Luna.
pub fn chat_models() -> Vec<ChatModel> {
    vec![ChatModel::luna()]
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
        for provider in Provider::ALL {
            assert_eq!(Provider::from_slug(provider.slug()), Some(provider));
        }
        assert_eq!(Provider::from_slug("opencode-zen"), None, "the removed provider");
    }

    #[test]
    fn a_chat_model_key_names_its_provider_and_id() {
        assert_eq!(ChatModel::luna().key(), "openai/gpt-6-luna");
    }

    /// Decision 2: OpenAI's model is the default, and the catalogue offers it.
    #[test]
    fn the_default_chat_model_is_luna() {
        assert_eq!(ChatModel::default(), ChatModel::luna());
        assert!(chat_models().contains(&ChatModel::default()));
    }

    /// ook-reader's `the_chat_offers_every_gemini_model_then_luna`, OpenAI's half (#247): the
    /// picker's catalogue. #253 adds Gemini's models after Luna.
    #[test]
    fn the_chat_offers_luna() {
        assert_eq!(chat_models(), [ChatModel::luna()]);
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
