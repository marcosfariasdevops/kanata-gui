//! The smoke test's steps on the keyboard page: a layer added, renamed and deleted; the key edit panel on a key with each
//! kind of action, its fields named for a screen reader; an output key searched and picked; the key disabled, applied on trial and kept; reset, then
//! discarded; reset again and left unapplied, which the Quit question then names.

use kanata_gui_session::{Answered, Changes, Event};

use super::Window;

/// The page's steps; they leave a change that is not applied.
pub fn run(window: &mut Window) {
    window.press("keyboard");
    editable(window);
    window.named("the keyboard page and its layers");
    layers(window);

    pick_a_key(window);
    look_at_tap_hold(window);
    look_at_macro(window);
    look_at_one_shot(window);
    look_at_tap_dance_and_caps_word(window);
    look_at_unicode_and_mouse(window);

    edit_key(window, "Disable");
    unapplied(window);
    window.named("the unapplied change");
    window.press("applyChanges");
    window.until("the countdown", |e| {
        matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
    });
    window.named("the change on trial");
    window.press("keepChanges");
    window.until("the answer", |e| {
        matches!(e, Event::Answered(Answered::Kept)).then_some(())
    });

    edit_key(window, "Reset");
    unapplied(window);
    window.press("discardChanges");
    window.until("no change", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });

    edit_key(window, "Reset");
    unapplied(window);
}

/// Whether `changes` let the preset's keys be changed now.
fn can_edit(changes: &Changes) -> bool {
    changes.editable && changes.revert_in.is_none() && !changes.busy
}

/// Runs the window until the active preset's keys can be changed.
fn editable(window: &mut Window) {
    let now = window.last(|e| match e {
        Event::Changes(c) => Some(can_edit(c)),
        _ => None,
    });
    if now != Some(true) {
        window.until("a preset whose keys can be changed", |e| {
            matches!(e, Event::Changes(c) if can_edit(c)).then_some(())
        });
    }
}

/// Runs the window until a change is there to apply.
fn unapplied(window: &mut Window) {
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
}

/// A layer added by its name, renamed, and deleted (no key points at it, so nothing is asked).
fn layers(window: &mut Window) {
    for (button, name) in [("addLayer", "nav"), ("layer.rename", "nav2")] {
        window.press(button);
        assert!(
            window.app.shown("layerNameDialog"),
            "{button} opens no dialog"
        );
        window.named("the layer name dialog");
        window.type_into("layerNameField", name);
        window.press("layerNameOk");
        window.until("the layer named", |e| {
            matches!(e, Event::Keyboard(v) if v.layers.iter().any(|t| t.shown && t.name == name))
                .then_some(())
        });
        window.wait_for("the name dialog to close", |app| {
            !app.shown("layerNameDialog")
        });
    }
    window.named("the layers");
    window.press("layer.delete");
    window.until("the layer deleted", |e| {
        matches!(e, Event::Keyboard(v) if v.layers.len() == 1).then_some(())
    });
}

/// Opens the key edit panel on the first key of the keyboard.
fn open_panel(window: &mut Window) {
    editable(window);
    window.press("keycap");
    window.wait_for("the key edit panel", |app| app.shown("keyPanel"));
    window.named("the key edit panel");
}

/// Closes the key edit panel; what was chosen in it stays.
fn leave(window: &Window) {
    window.press("keyPanelClose");
    window.wait_for("the key edit panel to close", |app| !app.shown("keyPanel"));
}

/// Opens the panel, chooses the action `kind` (the panel's name of it), which is set at once, and closes it.
fn edit_key(window: &mut Window, kind: &str) {
    open_panel(window);
    window.choose_kind(kind);
    leave(window);
}

/// The output key (#278): a search finds a media key, picking it makes the change, a key pressed on the keyboard while the
/// panel is open keeps it open, and the reset takes the change back.
fn pick_a_key(window: &mut Window) {
    open_panel(window);
    window.type_into("keySearch", "volume");
    window.named("the keys a search finds");
    window.press("keyFound0");
    unapplied(window);
    window.type_into("keySearch", "");
    window.press("keyChoice0");
    window.named("the keys to pick from");
    window.press("keycap");
    assert!(window.app.shown("keyPanel"), "another key closes the panel");
    window.press("keyReset");
    window.until("no change", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
    leave(window);
}

/// A tap-hold (#33), whose fields are all named: with no tap key picked the panel says what it needs.
fn look_at_tap_hold(window: &mut Window) {
    open_panel(window);
    window.choose_kind("TapHold");
    window.named("the tap-hold fields");
    assert!(
        window.app.shown("keyMissing"),
        "a tap-hold with no tap key is not told to need more"
    );
    leave(window);
}

/// A macro (#35), whose steps and fields are all named: with no step the panel says what it needs, and with delays added
/// there are steps to move, change and remove.
fn look_at_macro(window: &mut Window) {
    open_panel(window);
    window.choose_kind("Macro");
    window.named("the macro fields");
    assert!(
        window.app.shown("keyMissing"),
        "a macro with no step is not told to need more"
    );
    window.press("macroAddDelay");
    window.press("macroAddDelay");
    window.named("the macro with steps");
    for name in [
        "macroStepChange0",
        "macroStepUp1",
        "macroStepDown0",
        "macroStepRemove1",
    ] {
        window.press(name);
    }
    leave(window);
}

/// A one-shot (#34), whose fields are all named.
fn look_at_one_shot(window: &mut Window) {
    open_panel(window);
    window.choose_kind("OneShot");
    window.named("the one-shot fields");
    leave(window);
}

/// A tap-dance and a caps-word (#71), whose fields are all named: a tap-dance with no steps says what it needs, and has
/// no delay to add.
fn look_at_tap_dance_and_caps_word(window: &mut Window) {
    open_panel(window);
    window.choose_kind("TapDance");
    window.named("the tap-dance fields");
    assert!(
        window.app.shown("keyMissing"),
        "a tap-dance with no step is not told to need more"
    );
    assert!(
        !window.app.shown("macroAddDelay"),
        "a tap-dance offers a delay step"
    );
    window.choose_kind("CapsWord");
    window.named("the caps-word fields");
    leave(window);
}

/// A Unicode character (#41) and each mouse action (#42), whose fields are all named; a mouse button needs nothing more,
/// so it is set.
fn look_at_unicode_and_mouse(window: &mut Window) {
    open_panel(window);
    for kind in ["Unicode", "MouseButton", "MouseWheel", "MouseMove"] {
        window.choose_kind(kind);
        window.named(&format!("the {kind} fields"));
    }
    leave(window);
    edit_key(window, "MouseButton");
}
