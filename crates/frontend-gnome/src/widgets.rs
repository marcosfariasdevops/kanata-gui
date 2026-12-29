//! What every page builds the same way: a control's name for a screen reader, the question before a change; and what the
//! smoke test asks of the widgets on screen: one found by its name and pressed, a question answered, the controls a screen
//! reader would find without a name.

use adw::prelude::*;
use gtk::glib;
use kanata_gui_core::text::Message;

use crate::text;

/// Gives `widget` `words` as its tooltip and its name for a screen reader: a button that shows an icon alone.
pub fn name(widget: &impl IsA<gtk::Widget>, words: &str) {
    widget.set_tooltip_text(Some(words));
    label(widget, words);
    // why: a menu button's own toggle inside it is the control a screen reader lands on, and GTK does not pass the name on
    if let Some(toggle) = widget
        .dynamic_cast_ref::<gtk::MenuButton>()
        .and_then(WidgetExt::first_child)
    {
        label(&toggle, words);
    }
}

/// Gives `widget` `words` as its name for a screen reader.
pub fn label(widget: &impl IsA<gtk::Widget>, words: &str) {
    widget
        .upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(words)]);
}

/// A question before a change: `heading`, `body` under it, Cancel and the response `id` with the button `label` (the
/// shared code's words with their mnemonic). A risky change is the destructive choice with Cancel the default, any other
/// the suggested default. The page connects the response; Cancel, Esc and closing answer `cancel`.
pub fn question(
    heading: &str,
    body: Option<&str>,
    id: &str,
    label: &str,
    risky: bool,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(heading), body);
    dialog.set_heading_use_markup(false);
    dialog.set_body_use_markup(false);
    let cancel = text::show(&Message::Cancel);
    dialog.add_responses(&[("cancel", cancel.as_str()), (id, label)]);
    dialog.set_close_response("cancel");
    if risky {
        dialog.set_response_appearance(id, adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
    } else {
        dialog.set_response_appearance(id, adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some(id));
    }
    dialog
}

/// Calls `each` on `widget` and every widget under it, depth first.
fn walk(widget: &gtk::Widget, each: &mut impl FnMut(&gtk::Widget)) {
    each(widget);
    let mut child = widget.first_child();
    while let Some(current) = child {
        walk(&current, each);
        child = current.next_sibling();
    }
}

/// Every widget on screen: in the windows, and in the dialogs and popovers over them.
fn on_screen() -> Vec<gtk::Widget> {
    let mut shown = Vec::new();
    for window in gtk::Window::list_toplevels() {
        walk(&window, &mut |widget| {
            if widget.is_mapped() {
                shown.push(widget.clone());
            }
        });
    }
    shown
}

/// The widget on screen whose name is `name`.
pub fn find_shown(name: &str) -> Option<gtk::Widget> {
    on_screen()
        .into_iter()
        .find(|widget| widget.widget_name().as_str() == name)
}

/// Activates the action `name` (`<group>.<name>`) of a widget on screen, as its menu would; false when none has it.
pub fn activate_shown(name: &str) -> bool {
    on_screen()
        .iter()
        .any(|widget| widget.activate_action(name, None).is_ok())
}

/// Presses `widget` as a click or the keyboard would: a button is clicked, anything else activated (a row, a switch, a
/// check button). False when it is not sensitive or cannot be activated.
pub fn press(widget: &gtk::Widget) -> bool {
    if !widget.is_sensitive() {
        return false;
    }
    if let Some(button) = widget.downcast_ref::<gtk::Button>() {
        button.emit_clicked();
        return true;
    }
    widget.activate()
}

/// Sets the text of `widget`, an editable field or a text view, as typing it would; false for any other widget.
pub fn type_text(widget: &gtk::Widget, words: &str) -> bool {
    if let Some(editable) = widget.dynamic_cast_ref::<gtk::Editable>() {
        editable.set_text(words);
        return true;
    }
    if let Some(view) = widget.downcast_ref::<gtk::TextView>() {
        view.buffer().set_text(words);
        return true;
    }
    false
}

/// Answers the question on screen that has the enabled response `response`, as a click on its button would, and closes
/// it; false when there is none.
pub fn answer(response: &str) -> bool {
    let dialog = on_screen().into_iter().find_map(|widget| {
        widget
            .downcast::<adw::AlertDialog>()
            .ok()
            .filter(|dialog| dialog.has_response(response) && dialog.is_response_enabled(response))
    });
    let Some(dialog) = dialog else {
        return false;
    };
    dialog.emit_by_name_with_details::<()>(
        "response",
        glib::Quark::from_str(response),
        &[&response],
    );
    dialog.force_close();
    true
}

/// Closes every dialog on screen, as Esc would; how many it closed.
pub fn close_dialogs() -> usize {
    let dialogs: Vec<adw::Dialog> = on_screen()
        .into_iter()
        .filter_map(|widget| widget.downcast::<adw::Dialog>().ok())
        .collect();
    for dialog in &dialogs {
        dialog.force_close();
    }
    dialogs.len()
}

/// The roles of a control a user operates, which a screen reader must be able to name.
const CONTROLS: [gtk::AccessibleRole; 15] = [
    gtk::AccessibleRole::Button,
    gtk::AccessibleRole::Checkbox,
    gtk::AccessibleRole::ComboBox,
    gtk::AccessibleRole::Link,
    gtk::AccessibleRole::MenuItem,
    gtk::AccessibleRole::MenuItemCheckbox,
    gtk::AccessibleRole::MenuItemRadio,
    gtk::AccessibleRole::Radio,
    gtk::AccessibleRole::SearchBox,
    gtk::AccessibleRole::Slider,
    gtk::AccessibleRole::SpinButton,
    gtk::AccessibleRole::Switch,
    gtk::AccessibleRole::Tab,
    gtk::AccessibleRole::TextBox,
    gtk::AccessibleRole::ToggleButton,
];

/// Whether GTK names `widget` for a screen reader: its accessible label or the widget that labels it, or the text it
/// holds, from which GTK names a button (its label, or a label inside it). A control inside a row of libadwaita's is named
/// by the row's title, which the row gives it.
fn named(widget: &gtk::Widget) -> bool {
    if gtk::test_accessible_has_property(widget, gtk::AccessibleProperty::Label)
        || gtk::test_accessible_has_relation(widget, gtk::AccessibleRelation::LabelledBy)
    {
        return true;
    }
    if widget
        .downcast_ref::<gtk::Button>()
        .and_then(gtk::Button::label)
        .is_some_and(|label| !label.is_empty())
        || widget
            .downcast_ref::<gtk::CheckButton>()
            .and_then(gtk::CheckButton::label)
            .is_some_and(|label| !label.is_empty())
    {
        return true;
    }
    let mut holds_text = false;
    walk(widget, &mut |inner| {
        if inner.is_mapped()
            && inner
                .downcast_ref::<gtk::Label>()
                .is_some_and(|label| !label.text().is_empty())
        {
            holds_text = true;
        }
    });
    if holds_text {
        return true;
    }
    let mut parent = widget.parent();
    while let Some(current) = parent {
        if current
            .downcast_ref::<adw::PreferencesRow>()
            .is_some_and(|row| !row.title().is_empty())
        {
            return true;
        }
        // why: a toast's close button is libadwaita's own, with its own words as the tooltip, not this app's control
        if current.type_().name() == "AdwToastWidget"
            && widget.tooltip_text().is_some_and(|tip| !tip.is_empty())
        {
            return true;
        }
        parent = current.parent();
    }
    false
}

/// The controls on screen that a screen reader would find without a name: each as its type, its name and its role.
pub fn unnamed_controls() -> Vec<String> {
    on_screen()
        .iter()
        .filter(|widget| CONTROLS.contains(&gtk::prelude::AccessibleExt::accessible_role(*widget)))
        .filter(|widget| !named(widget))
        .map(|widget| {
            let mut parents = Vec::new();
            let mut parent = widget.parent();
            while let Some(current) = parent {
                parents.push(current.type_().name());
                parent = current.parent();
            }
            format!(
                "{} {:?} {:?} in {}",
                widget.type_().name(),
                widget.widget_name().as_str(),
                gtk::prelude::AccessibleExt::accessible_role(widget),
                parents.join(" < ")
            )
        })
        .collect()
}
