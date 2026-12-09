//! The key edit panel (#19) as a `QObject`, for the Keyboard page: core's [`Panel`] open on one key of the keyboard view
//! the session sent last, its state converted for the QML, and the action it gives forwarded to the session (ADR 0008).
//! Every decision is the panel's: this converts rows and names and decides nothing.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use kanata_gui_core::key_edit::{Kind, MODIFIERS, Panel};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, KeyboardView};

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The panel on one key of the shown layer, in finished words. `opened`: the panel is open on a key; it closes when
        /// the key or its layer is no longer shown. The key's `keyLabel`, `kanataName` and the shown layer's `layerName`.
        /// `kindNames` lists the actions offered, `kindKeys` a name of the frontend's own for each (an `objectName` part), and
        /// `kind` is the row of the chosen one; `wantsKey`, `wantsModifiers`,
        /// `wantsLayer` and `resets` say what the chosen one needs. `output` is the output key picked, or the words for
        /// none; `modifierNames` the modifiers, `held` a bit per row of those held. `targetNames` the layers a layer action
        /// can point at, `target` the row of the chosen one (-1 for none). `resetNote` what the reset does on this layer.
        /// `canAccept`: the choice is complete.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, opened)]
        #[qproperty(QString, key_label)]
        #[qproperty(QString, kanata_name)]
        #[qproperty(QString, layer_name)]
        #[qproperty(QStringList, kind_names)]
        #[qproperty(QStringList, kind_keys)]
        #[qproperty(i32, kind)]
        #[qproperty(bool, wants_key)]
        #[qproperty(bool, wants_modifiers)]
        #[qproperty(bool, wants_layer)]
        #[qproperty(bool, resets)]
        #[qproperty(QString, output)]
        #[qproperty(QStringList, modifier_names)]
        #[qproperty(i32, held)]
        #[qproperty(QStringList, target_names)]
        #[qproperty(i32, target)]
        #[qproperty(QString, reset_note)]
        #[qproperty(bool, can_accept)]
        type KeyEditor = super::KeyEditorRust;

        /// Open the panel on the key with evdev `code`; false when the keyboard view cannot change it.
        #[qinvokable]
        fn open_key(self: Pin<&mut KeyEditor>, code: i32) -> bool;

        /// Choose the action of the row `row` of `kindNames`.
        #[qinvokable]
        fn choose_kind(self: Pin<&mut KeyEditor>, row: i32);

        /// Pick the output key with evdev `code`, from the on-screen keyboard.
        #[qinvokable]
        fn pick(self: Pin<&mut KeyEditor>, code: i32) -> bool;

        /// Pick the output key that was pressed, by its native scan code (the XKB keycode); false for none.
        #[qinvokable]
        fn press(self: Pin<&mut KeyEditor>, scan_code: i32) -> bool;

        /// Hold the modifier of the row `row` of `modifierNames`, or not.
        #[qinvokable]
        fn toggle(self: Pin<&mut KeyEditor>, row: i32);

        /// Point the layer action at the layer of the row `row` of `targetNames`.
        #[qinvokable]
        fn choose_target(self: Pin<&mut KeyEditor>, row: i32);

        /// Set the key's action on the shown layer, and close the panel.
        #[qinvokable]
        fn accept(self: Pin<&mut KeyEditor>);

        /// Close the panel and change nothing.
        #[qinvokable]
        fn cancel(self: Pin<&mut KeyEditor>);
    }

    impl cxx_qt::Threading for KeyEditor {}
    impl cxx_qt::Initialize for KeyEditor {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
pub struct KeyEditorRust {
    opened: bool,
    key_label: QString,
    kanata_name: QString,
    layer_name: QString,
    kind_names: QStringList,
    kind_keys: QStringList,
    kind: i32,
    wants_key: bool,
    wants_modifiers: bool,
    wants_layer: bool,
    resets: bool,
    output: QString,
    modifier_names: QStringList,
    held: i32,
    target_names: QStringList,
    target: i32,
    reset_note: QString,
    can_accept: bool,
    /// The view the session sent last; none before the first.
    view: Option<KeyboardView>,
    /// The panel while it is open.
    panel: Option<Panel>,
}

impl Default for KeyEditorRust {
    fn default() -> Self {
        Self {
            opened: false,
            key_label: QString::default(),
            kanata_name: QString::default(),
            layer_name: QString::default(),
            kind_names: QStringList::default(),
            kind_keys: QStringList::default(),
            kind: -1,
            wants_key: false,
            wants_modifiers: false,
            wants_layer: false,
            resets: false,
            output: QString::default(),
            modifier_names: Panel::modifier_names().iter().map(words).collect(),
            held: 0,
            target_names: QStringList::default(),
            target: -1,
            reset_note: QString::default(),
            can_accept: false,
            view: None,
            panel: None,
        }
    }
}

fn words(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// The frontend's own name of a kind, for the QML's object names (docs/frontends.md: enums, named at the edge).
const fn key(kind: Kind) -> &'static str {
    match kind {
        Kind::Key => "Key",
        Kind::KeyWithMods => "KeyWithMods",
        Kind::Disable => "Disable",
        Kind::LayerWhileHeld => "LayerWhileHeld",
        Kind::LayerSwitch => "LayerSwitch",
        Kind::Reset => "Reset",
    }
}

/// A row of a list as QML's int, -1 for none.
fn row(at: Option<usize>) -> i32 {
    at.and_then(|at| i32::try_from(at).ok()).unwrap_or(-1)
}

impl ffi::KeyEditor {
    fn open_key(mut self: Pin<&mut Self>, code: i32) -> bool {
        let panel = u16::try_from(code).ok().and_then(|code| {
            self.rust()
                .view
                .as_ref()
                .and_then(|view| Panel::open(view, code))
        });
        let opened = panel.is_some();
        self.as_mut().rust_mut().panel = panel;
        self.show();
        opened
    }

    fn choose_kind(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            let kind: Option<Kind> = usize::try_from(at)
                .ok()
                .and_then(|at| panel.editor.kinds.get(at).copied());
            if let Some(kind) = kind {
                panel.set_kind(kind);
            }
        });
    }

    fn pick(self: Pin<&mut Self>, code: i32) -> bool {
        let mut picked = false;
        self.change(|panel| picked = u16::try_from(code).is_ok_and(|code| panel.pick(code)));
        picked
    }

    fn press(self: Pin<&mut Self>, scan_code: i32) -> bool {
        let mut picked = false;
        self.change(|panel| picked = u32::try_from(scan_code).is_ok_and(|code| panel.press(code)));
        picked
    }

    fn toggle(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(modifier) = usize::try_from(at).ok().and_then(|at| MODIFIERS.get(at)) {
                panel.toggle(*modifier);
            }
        });
    }

    fn choose_target(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            let id = usize::try_from(at)
                .ok()
                .and_then(|at| panel.editor.targets.get(at))
                .map(|target| target.id);
            if let Some(id) = id {
                panel.set_layer(id);
            }
        });
    }

    fn accept(mut self: Pin<&mut Self>) {
        let panel = self.as_mut().rust_mut().panel.take();
        if let Some((code, action)) = panel.and_then(|p| p.action().map(|a| (p.code, a))) {
            hub::with(|session| session.set_key(code, action));
        }
        self.show();
    }

    fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().panel = None;
        self.show();
    }

    /// Changes the open panel with `change`, then shows it.
    fn change(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Panel)) {
        if let Some(panel) = self.as_mut().rust_mut().panel.as_mut() {
            change(panel);
        }
        self.show();
    }

    /// Sets the properties from the panel, or closes it.
    fn show(mut self: Pin<&mut Self>) {
        let Some(panel) = self.rust().panel.clone() else {
            self.set_opened(false);
            return;
        };
        let kind = panel.choice.kind;
        let output = self
            .rust()
            .view
            .as_ref()
            .and_then(|view| panel.output(view))
            .unwrap_or(Message::NoOutputKey);
        let held = MODIFIERS
            .iter()
            .enumerate()
            .filter(|(_, m)| panel.choice.mods.contains(m))
            .fold(0, |bits, (at, _)| bits | (1 << at));
        self.as_mut().set_key_label(words(&panel.label));
        self.as_mut()
            .set_kanata_name(QString::from(panel.kanata_name.as_str()));
        self.as_mut()
            .set_layer_name(QString::from(panel.layer.as_str()));
        self.as_mut().set_kind_keys(
            panel
                .editor
                .kinds
                .iter()
                .map(|kind| QString::from(key(*kind)))
                .collect(),
        );
        self.as_mut().set_kind_names(
            panel
                .editor
                .kinds
                .iter()
                .map(|kind| words(&kind.message()))
                .collect(),
        );
        self.as_mut()
            .set_kind(row(panel.editor.kinds.iter().position(|k| *k == kind)));
        self.as_mut().set_wants_key(kind.wants_key());
        self.as_mut().set_wants_modifiers(kind == Kind::KeyWithMods);
        self.as_mut().set_wants_layer(kind.wants_layer());
        self.as_mut().set_resets(kind == Kind::Reset);
        self.as_mut().set_output(words(&output));
        self.as_mut().set_held(held);
        self.as_mut().set_target_names(
            panel
                .editor
                .targets
                .iter()
                .map(|target| QString::from(target.name.as_str()))
                .collect(),
        );
        self.as_mut().set_target(row(panel
            .editor
            .targets
            .iter()
            .position(|t| Some(t.id) == panel.choice.layer)));
        self.as_mut().set_reset_note(words(&panel.editor.reset));
        self.as_mut().set_can_accept(panel.action().is_some());
        self.set_opened(true);
    }

    /// Runs on the UI thread: the view the session sent. An open panel follows it, or closes when its key or layer is
    /// no longer shown.
    fn hear(mut self: Pin<&mut Self>, view: KeyboardView) {
        let open = self.rust().panel.is_some();
        {
            let mut this = self.as_mut().rust_mut();
            let this = &mut *this;
            if let Some(panel) = this.panel.as_mut()
                && !panel.follow(&view)
            {
                this.panel = None;
            }
            this.view = Some(view);
        }
        if open {
            self.show();
        }
    }
}

impl cxx_qt::Initialize for ffi::KeyEditor {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let Event::Keyboard(view) = event else {
                return true;
            };
            let view = (**view).clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(view)).is_ok()
        });
    }
}
