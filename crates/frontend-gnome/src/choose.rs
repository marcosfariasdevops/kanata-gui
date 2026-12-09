//! The file chooser a page opens: the desktop's own (a portal in a sandbox), titled with the shared code's words. It only
//! hands the chosen path on; the session reads the file (ADR 0008).

use std::path::PathBuf;

use gtk::gio;
use gtk::prelude::*;
use kanata_gui_core::text::Message;

use crate::text;

/// Opens the file chooser over the window `widget` is in, titled `title`; with `filter`, it lists the files whose names
/// match its pattern (`*.kbd`) under its words. Calls `chosen` with the path of the file the user picked, and not at all
/// when they cancel or the file has no local path.
pub fn file(
    widget: &impl IsA<gtk::Widget>,
    title: &Message,
    filter: Option<(&Message, &str)>,
    chosen: impl FnOnce(PathBuf) + 'static,
) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title(&text::plain(title));
    dialog.set_modal(true);
    if let Some((words, pattern)) = filter {
        let only = gtk::FileFilter::new();
        only.set_name(Some(&text::plain(words)));
        only.add_pattern(pattern);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&only);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&only));
    }
    let parent = widget.root().and_downcast::<gtk::Window>();
    dialog.open(parent.as_ref(), None::<&gio::Cancellable>, move |result| {
        if let Some(path) = result.ok().and_then(|picked| picked.path()) {
            chosen(path);
        }
    });
}
