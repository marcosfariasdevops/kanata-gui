//! KDE's form of the shared code's words (ADR 0011): the adapter. A message comes finished and with its role; this puts on it
//! what KDE's guidelines ask of the role and nothing else decides it: the mnemonic (`&`), title capitalization of the
//! English, the colon after a form label and the ellipsis after an action that asks for more.

use kanata_gui_core::text::{self, Message, Role};

/// The message as the QML shows it.
pub fn qt(message: &Message) -> String {
    let shown = text::show(message);
    let words = if !shown.translated
        && matches!(
            shown.role,
            Role::Title | Role::Heading | Role::Button | Role::MenuItem
        ) {
        shown.title_case()
    } else {
        shown.text.clone()
    };
    let mut marked = String::with_capacity(words.len() + 1);
    for (at, c) in words.chars().enumerate() {
        if shown.mnemonic == Some(at) {
            marked.push('&');
        }
        // a mark of its own, so a literal `&` is written twice; a plain label shows it as it is
        if c == '&' && shown.role.takes_mnemonic() {
            marked.push('&');
        }
        marked.push(c);
    }
    let marked = if shown.asks {
        text::show(&Message::Ellipsis { label: marked }).text
    } else {
        marked
    };
    if shown.role == Role::FormLabel {
        text::show(&Message::Colon { label: marked }).text
    } else {
        marked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_marks_its_mnemonic_the_qt_way() {
        assert_eq!(qt(&Message::Start), "&Start");
        assert_eq!(qt(&Message::Stop), "S&top");
    }

    #[test]
    fn a_form_label_takes_its_colon() {
        assert_eq!(qt(&Message::LabelLayer), "Layer:");
    }

    #[test]
    fn a_title_is_in_title_capitalization_and_a_sentence_is_not() {
        assert_eq!(qt(&Message::QuitTitle), "Quit Kanata?");
        assert_eq!(
            qt(&Message::JournalTitle { count: 10 }),
            "Last 10 Journal Lines"
        );
        assert_eq!(qt(&Message::UnitStopped), "Stopped");
        assert_eq!(qt(&Message::LinkLost), "Lost, reconnecting…");
    }

    #[test]
    fn an_ampersand_in_a_value_is_escaped_for_a_button_only() {
        // a value reaches a sentence as it is; only the mnemonic mark is Qt's
        assert_eq!(
            qt(&Message::Verbatim {
                text: "a & b".into()
            }),
            "a & b"
        );
    }
}
