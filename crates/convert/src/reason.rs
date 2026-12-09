//! Why a text cannot become an app preset: every construct that blocks it, in kanata's words (ADR 0030).

use kanata_gui_core::text::Message;

/// One thing that blocks a conversion. The words in it are kanata's, shown as they are; the sentence around them is
/// core's ([`Reason::message`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// kanata's own parser does not accept the text: its message.
    Invalid(String),
    /// A top-level form the model has no place for (`defseq`, `include`).
    Form(String),
    /// A `defcfg` option the model has no place for, or sets to a value it cannot hold.
    Option(String),
    /// A key of `defsrc` that the physical layout has not: kanata's name of it, or its code when it has none here.
    Key(String),
    /// A key's action the model has no place for.
    Action {
        /// kanata's word for the action (`tap-dance`, `fork`), or a short description of the form it has.
        what: String,
        /// The layer's name.
        layer: String,
        /// kanata's name of the key.
        key: String,
    },
}

impl Reason {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Invalid(reason) => Message::ConvertInvalid {
                reason: reason.clone(),
            },
            Self::Form(form) => Message::ConvertForm { form: form.clone() },
            Self::Option(option) => Message::ConvertOption {
                option: option.clone(),
            },
            Self::Key(key) => Message::ConvertKey { key: key.clone() },
            Self::Action { what, layer, key } => Message::ConvertAction {
                what: what.clone(),
                layer: layer.clone(),
                key: key.clone(),
            },
        }
    }
}

/// A conversion that was refused, with every reason (never empty), in the order the text has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reasons: Vec<Reason>,
}

impl Refusal {
    pub(crate) fn new(reasons: Vec<Reason>) -> Self {
        Self { reasons }
    }

    pub(crate) fn one(reason: Reason) -> Self {
        Self::new(vec![reason])
    }

    /// The reasons as the user reads them.
    #[must_use]
    pub fn messages(&self) -> Vec<Message> {
        self.reasons.iter().map(Reason::message).collect()
    }
}
