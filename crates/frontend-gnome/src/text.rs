//! GNOME's form of the shared code's words (ADR 0011, ADR 0031): the adapter. A message comes finished and with its role;
//! this puts on it what GNOME's guidelines ask of the role and nothing else decides it: the mnemonic (`_`, for a widget
//! with `use-underline`), and header capitalization of the English for a title, a heading, a button or a menu item. A form
//! label takes no colon: libadwaita's rows put it in their title, which takes none.

use kanata_gui_core::text::{self, Message, Role, Shown};

/// The message with its mnemonic as GTK writes it (`_` before the letter), for a widget that reads one (`use-underline`):
/// a button, a menu item, a switch's or a field's row.
pub fn show(message: &Message) -> String {
    adapt(&text::show(message), true)
}

/// The message without a mnemonic: a title, a sentence, a tooltip, an accessible name, and any widget that reads no
/// mnemonic.
pub fn plain(message: &Message) -> String {
    adapt(&text::show(message), false)
}

/// The message plain, escaped for a label that reads Pango markup: the description of a libadwaita page, group or status
/// page, which has no switch to read plain text.
pub fn markup(message: &Message) -> String {
    gtk::glib::markup_escape_text(&plain(message)).to_string()
}

/// GNOME's form of a shown message: header capitalization on the untranslated English of a title, a heading, a button
/// or a menu item (a value filled in keeps its capitals); with `mnemonic`, `_` before the mnemonic's letter and a literal
/// `_` written twice, in a role that takes one.
fn adapt(shown: &Shown, mnemonic: bool) -> String {
    let words = if !shown.translated
        && matches!(
            shown.role,
            Role::Title | Role::Heading | Role::Button | Role::MenuItem
        ) {
        shown.title_case()
    } else {
        shown.text.clone()
    };
    if !mnemonic || !shown.role.takes_mnemonic() {
        return words;
    }
    let mut marked = String::with_capacity(words.len() + 1);
    for (at, c) in words.chars().enumerate() {
        if shown.mnemonic == Some(at) {
            marked.push('_');
        }
        // a mark of its own, so a literal `_` is written twice; a plain label shows it as it is
        if c == '_' {
            marked.push('_');
        }
        marked.push(c);
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, role: Role, mnemonic: Option<usize>, translated: bool) -> Shown {
        Shown {
            text: text.into(),
            role,
            mnemonic,
            translated,
            filled: vec![],
        }
    }

    #[test]
    fn a_button_marks_its_mnemonic_the_gtk_way() {
        assert_eq!(show(&Message::Start), "_Start");
        assert_eq!(show(&Message::Stop), "S_top");
        assert_eq!(plain(&Message::Stop), "Stop");
    }

    #[test]
    fn a_form_label_takes_no_colon() {
        assert_eq!(plain(&Message::LabelLayer), "Layer");
    }

    #[test]
    fn a_title_is_in_header_capitalization_and_a_sentence_is_not() {
        assert_eq!(plain(&Message::QuitTitle), "Quit Kanata?");
        assert_eq!(
            plain(&Message::JournalTitle { count: 10 }),
            "Last 10 Journal Lines"
        );
        assert_eq!(plain(&Message::UnitStopped), "Stopped");
        assert_eq!(plain(&Message::LinkLost), "Lost, reconnecting…");
    }

    #[test]
    fn a_literal_underscore_is_written_twice_where_a_mnemonic_is_read() {
        assert_eq!(
            adapt(&shown("snake_case", Role::MenuItem, Some(0), true), true),
            "_snake__case"
        );
        assert_eq!(
            adapt(&shown("snake_case", Role::MenuItem, Some(0), true), false),
            "snake_case"
        );
        assert_eq!(
            adapt(&shown("a_b", Role::Sentence, None, false), true),
            "a_b"
        );
    }

    #[test]
    fn a_translation_keeps_the_capitals_its_translator_wrote() {
        assert_eq!(
            adapt(&shown("iniciar agora", Role::Button, None, true), true),
            "iniciar agora"
        );
        assert_eq!(
            adapt(&shown("start now", Role::Button, None, false), true),
            "Start Now"
        );
    }
}
