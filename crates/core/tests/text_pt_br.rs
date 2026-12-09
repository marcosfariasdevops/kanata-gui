//! The text in Portuguese (Brazil): the catalog is compiled from `po/pt_BR.po` with `msgfmt` when the test runs, and the locale
//! is the process's, so these tests have a binary of their own (ADR 0011). They need the locale `pt_BR.UTF-8` installed (the
//! CI image has it).

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Once;

use gettextrs::{LocaleCategory, setlocale};
use kanata_gui_core::text::{self, Message, Role};

/// Compiles `po/pt_BR.po` into a temporary catalog directory and points the process at it in Portuguese, once.
fn portuguese() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("kanata-gui-text-{}", std::process::id()));
        let mo = dir.join("pt_BR/LC_MESSAGES");
        std::fs::create_dir_all(&mo).expect("a temporary directory");
        let status = Command::new("msgfmt")
            .arg("--output-file")
            .arg(mo.join("kanata-gui.mo"))
            .arg(root.join("po/pt_BR.po"))
            .status()
            .expect("msgfmt runs");
        assert!(status.success(), "msgfmt failed on po/pt_BR.po");
        text::init(&dir);
        // SAFETY: the Once runs it before any test of this binary reads a message, and the others wait for it
        let set = unsafe { setlocale(LocaleCategory::LcMessages, "pt_BR.UTF-8") };
        assert!(set.is_some(), "the locale pt_BR.UTF-8 is not installed");
    });
}

#[test]
fn a_message_is_translated() {
    portuguese();
    let shown = text::show(&Message::UnitRunning);
    assert_eq!(shown.text, "Em execução");
    assert!(shown.translated);
}

#[test]
fn the_layout_notes_are_translated() {
    portuguese();
    assert_eq!(
        text::show(&Message::LayoutFallback).text,
        "Nenhum layout de teclado foi encontrado, então as teclas usam o layout americano."
    );
    assert_eq!(
        text::show(&Message::LayoutSystemDefault).text,
        "Seu ambiente de trabalho não informa o layout do teclado, então as teclas usam o layout padrão do sistema."
    );
}

#[test]
fn a_placeholder_is_filled_after_translation() {
    portuguese();
    assert_eq!(
        text::show(&Message::PortTaken { port: 5829 }).text,
        "Outro programa escuta na porta 5829; escolha outra porta"
    );
    assert_eq!(
        text::show(&Message::LinkConnected {
            version: "1.12.0".into()
        })
        .text,
        "Conectado ao kanata 1.12.0"
    );
}

#[test]
fn a_plural_follows_the_language_s_forms() {
    portuguese();
    assert_eq!(
        text::show(&Message::JournalTitle { count: 1 }).text,
        "Última linha do diário"
    );
    assert_eq!(
        text::show(&Message::JournalTitle { count: 10 }).text,
        "Últimas 10 linhas do diário"
    );
    // Portuguese reads zero as singular
    assert_eq!(
        text::show(&Message::JournalTitle { count: 0 }).text,
        "Última linha do diário"
    );
}

#[test]
fn the_mnemonic_moves_with_the_translation() {
    portuguese();
    let shown = text::show(&Message::Start);
    assert_eq!(shown.text, "Iniciar");
    assert_eq!(shown.mnemonic, Some(0));
    assert_eq!(shown.role, Role::Button);
    assert_eq!(text::show(&Message::Stop).mnemonic, Some(0));
}

#[test]
fn a_value_stays_as_it_is() {
    portuguese();
    assert_eq!(
        text::show(&Message::CheckRefused {
            diagnostics: "{diagnostics}".into()
        })
        .text,
        "O kanata recusou a configuração:\n{diagnostics}"
    );
}

#[test]
fn the_english_of_an_error_is_kept_for_the_log() {
    portuguese();
    assert_eq!(
        text::english(&Message::PortTaken { port: 5829 }),
        "Another program listens on port 5829; choose another port"
    );
}

#[test]
fn every_template_name_is_a_name_a_preset_can_have_in_portuguese() {
    portuguese();
    for template in kanata_gui_core::templates::Template::ALL {
        let shown = text::show(&template.name());
        assert!(shown.translated, "{:?}", template.name());
        assert!(
            kanata_gui_core::store::check_name(&shown.text).is_ok(),
            "{}",
            shown.text
        );
    }
}
