//! A **chat**'s state: its turns, and the reply in progress. Ported from ook-reader's
//! `src/chat/mod.rs` at `549b83d`. Its `markdown` module isn't ported (#244 decision 8):
//! `rune_kit::Markdown` renders replies, and its `safe_href` rule is [`crate::links::safe_href`].

use crate::{ChatError, Message, Reply};

/// Where the chat is: waiting for a question, thinking, writing a reply, or failed (its error).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Thinking,
    Replying(String),
    Failed(String),
}

/// The turns so far and the reply in progress.
#[derive(Debug, Default)]
pub struct Conversation {
    messages: Vec<Message>,
    status: Status,
    /// The indices in `messages` of replies kept cut off: by Stop, or by a failure after some
    /// text ([`Conversation::is_partial`]).
    partials: Vec<usize>,
}

impl Conversation {
    pub fn ask(&mut self, question: &str) -> bool {
        let question = question.trim();
        if question.is_empty() || matches!(self.status, Status::Thinking | Status::Replying(_)) {
            return false;
        }

        self.messages.push(Message::user(question));
        self.status = Status::Replying(String::new());

        true
    }

    pub fn think(&mut self) {
        if matches!(&self.status, Status::Replying(text) if text.is_empty()) {
            self.status = Status::Thinking;
        }
    }

    pub fn append(&mut self, delta: &str) {
        match &mut self.status {
            Status::Replying(text) => text.push_str(delta),
            Status::Thinking if !delta.is_empty() => {
                self.status = Status::Replying(delta.to_owned());
            }
            _ => {}
        }
    }

    pub fn stop(&mut self) {
        let text = match &mut self.status {
            Status::Thinking => String::new(),
            Status::Replying(text) => std::mem::take(text),
            _ => return,
        };
        self.status = Status::Idle;
        self.keep_partial(text);
    }

    /// Ends the reply in progress with its outcome. A failure after some text (a dropped
    /// connection, an error payload) keeps that text as an assistant message, as [`stop`] does,
    /// then shows the error (spec #264 decision 6): the next question sends it as history.
    ///
    /// [`stop`]: Conversation::stop
    pub fn settle(&mut self, outcome: Result<Reply, ChatError>) {
        let partial = match &mut self.status {
            Status::Replying(text) => std::mem::take(text),
            _ => String::new(),
        };
        self.status = match outcome {
            Ok(reply) => {
                self.messages.push(Message::assistant(reply.text));
                Status::Idle
            }
            Err(error) => {
                self.keep_partial(partial);
                Status::Failed(error.to_string())
            }
        };
    }

    /// Ends the reply in progress with `reason` and no reply, for a failure that isn't the
    /// provider's (no key to send with, the secret store unavailable: #266; a reply's task that
    /// panicked, #277). Any text that came is kept as an assistant message, as [`settle`] keeps it
    /// (decision 6). The question stays, so it can be asked again.
    ///
    /// [`settle`]: Conversation::settle
    pub fn fail(&mut self, reason: impl Into<String>) {
        let partial = match &mut self.status {
            Status::Thinking => String::new(),
            Status::Replying(text) => std::mem::take(text),
            _ => return,
        };
        self.keep_partial(partial);
        self.status = Status::Failed(reason.into());
    }

    /// Keeps a reply cut off before its end as an assistant message, if any text came.
    fn keep_partial(&mut self, text: String) {
        if !text.is_empty() {
            self.partials.push(self.messages.len());
            self.messages.push(Message::assistant(text));
        }
    }

    /// Whether message `i` is a reply cut off before its end ([`stop`], or [`settle`] and
    /// [`fail`] after some text): its last words may be half a word, or half a link's address,
    /// so `ook-ui` draws no links in it (#270).
    ///
    /// [`stop`]: Conversation::stop
    /// [`settle`]: Conversation::settle
    /// [`fail`]: Conversation::fail
    pub fn is_partial(&self, i: usize) -> bool {
        self.partials.contains(&i)
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn status(&self) -> &Status {
        &self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;
    use ook_core::ai::Provider;

    const EMPTY: ChatError = ChatError::Empty {
        provider: Provider::OpenAi,
    };

    fn reply(text: &str) -> Result<Reply, ChatError> {
        Ok(Reply { text: text.to_owned() })
    }

    #[test]
    fn asking_records_the_turn_and_waits() {
        let mut chat = Conversation::default();

        assert!(chat.ask("Which city?"));

        assert_eq!(chat.messages(), &[Message::user("Which city?")]);
        assert_eq!(chat.status(), &Status::Replying(String::new()));
    }

    #[test]
    fn a_blank_question_is_not_a_turn() {
        let mut chat = Conversation::default();

        assert!(!chat.ask("  \n"));

        assert!(chat.messages().is_empty());
        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn a_question_is_stored_trimmed() {
        let mut chat = Conversation::default();

        chat.ask("  Which city?\n");

        assert_eq!(chat.messages()[0].text(), "Which city?");
        assert_eq!(chat.messages()[0].role(), Role::User);
    }

    #[test]
    fn a_reply_lands_as_an_assistant_turn() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");

        chat.settle(reply("Ankh-Morpork"));

        assert_eq!(
            chat.messages(),
            &[Message::user("Which city?"), Message::assistant("Ankh-Morpork")]
        );
        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn a_failure_keeps_the_question_so_it_can_be_asked_again() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");

        chat.settle(Err(EMPTY));

        assert_eq!(chat.messages(), &[Message::user("Which city?")]);
        assert_eq!(chat.status(), &Status::Failed("OpenAI returned no answer.".to_owned()));
        assert!(chat.ask("Which city, again?"), "a failed chat accepts a new turn");
    }

    /// Decision 6 for a failure that isn't the provider's (a reply's task that panicked): the
    /// text that came is kept, with the reason under it.
    #[test]
    fn failing_after_text_keeps_the_partial() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.append("Ankh-");

        chat.fail("The reply stopped.");

        assert_eq!(
            chat.messages(),
            &[Message::user("Which city?"), Message::assistant("Ankh-")]
        );
        assert_eq!(chat.status(), &Status::Failed("The reply stopped.".to_owned()));
    }

    #[test]
    fn deltas_grow_the_reply_in_progress() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");

        chat.append("Ankh-");
        chat.append("Morpork");

        assert_eq!(chat.status(), &Status::Replying("Ankh-Morpork".to_owned()));
        assert_eq!(
            chat.messages(),
            &[Message::user("Which city?")],
            "the partial is not a finished turn yet"
        );
    }

    #[test]
    fn settling_a_streamed_reply_makes_one_assistant_turn() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.append("Ankh-Morpork");

        chat.settle(reply("Ankh-Morpork"));

        assert_eq!(
            chat.messages(),
            &[Message::user("Which city?"), Message::assistant("Ankh-Morpork")]
        );
        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn a_delta_with_no_reply_in_progress_is_ignored() {
        let mut chat = Conversation::default();

        chat.append("stray");

        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn asking_while_replying_is_refused() {
        let mut chat = Conversation::default();
        chat.ask("First?");
        chat.append("Half an ans");

        assert!(!chat.ask("Second?"));

        assert_eq!(chat.messages().len(), 1);
    }

    #[test]
    fn stopping_keeps_the_partial_as_an_assistant_turn() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.append("Ankh-");

        chat.stop();

        assert_eq!(
            chat.messages(),
            &[Message::user("Which city?"), Message::assistant("Ankh-")]
        );
        assert_eq!(chat.status(), &Status::Idle);
        assert!(chat.ask("And the river?"), "a stopped chat accepts a new turn");
    }

    /// A reply kept cut off (Stop, an error after text, a failure that isn't the provider's) is
    /// marked partial, so `ook-ui` draws no links in it (#270); a whole reply, and a question,
    /// are not.
    #[test]
    fn only_a_cut_off_reply_is_partial() {
        let mut chat = Conversation::default();
        chat.ask("One?");
        chat.append("Whole");
        chat.settle(reply("Whole"));
        chat.ask("Two?");
        chat.append("See https://exa");
        chat.stop();
        chat.ask("Three?");
        chat.append("Half");
        chat.settle(Err(EMPTY));
        chat.ask("Four?");
        chat.append("Hal");
        chat.fail("The reply stopped.");

        let partial: Vec<bool> = (0..chat.messages().len()).map(|i| chat.is_partial(i)).collect();
        assert_eq!(partial, [false, false, false, true, false, true, false, true]);
    }

    #[test]
    fn stopping_before_the_first_word_keeps_only_the_question() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");

        chat.stop();

        assert_eq!(chat.messages(), &[Message::user("Which city?")]);
        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn reasoning_before_the_first_word_is_thinking() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");

        chat.think();

        assert_eq!(chat.status(), &Status::Thinking);
    }

    #[test]
    fn the_first_word_ends_thinking() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.think();

        chat.append("");
        assert_eq!(chat.status(), &Status::Thinking, "an empty delta is not a word");

        chat.append("Ankh");
        assert_eq!(chat.status(), &Status::Replying("Ankh".to_owned()));
    }

    #[test]
    fn reasoning_after_the_first_word_is_ignored() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.append("Ankh");

        chat.think();

        assert_eq!(chat.status(), &Status::Replying("Ankh".to_owned()));
    }

    #[test]
    fn stopping_while_thinking_keeps_only_the_question() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.think();

        chat.stop();

        assert_eq!(chat.messages(), &[Message::user("Which city?")]);
        assert_eq!(chat.status(), &Status::Idle);
    }

    #[test]
    fn stopping_with_no_reply_in_progress_changes_nothing() {
        let mut chat = Conversation::default();
        chat.ask("Which city?");
        chat.settle(Err(EMPTY));

        chat.stop();

        assert_eq!(chat.messages(), &[Message::user("Which city?")]);
        assert_eq!(chat.status(), &Status::Failed("OpenAI returned no answer.".to_owned()));
    }
}
