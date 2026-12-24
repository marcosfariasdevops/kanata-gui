//! Importing a keyboard geometry (#46): a KLE or QMK file is read into a draft that waits here for the codes of its keys,
//! and the saved result goes to the library under the config directory. The rules are core's
//! ([`kanata_gui_core::geometry`]); this keeps the draft between the two steps and tells the frontend.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use kanata_gui_core::geometry::{self, Library, Refusal};
use kanata_gui_core::log;
use kanata_gui_core::service::Systemd;
use kanata_gui_core::text::{self, Message};

use super::{Input, Runner};
use crate::state::{CustomLayout, Event, GeometryDraft, GeometryRow};

/// The largest file read as a geometry: a keyboard's layout is a few KiB.
const MAX_BYTES: u64 = 1 << 20;

/// The text of the file, or why it cannot be read.
fn read(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    if u64::try_from(text.len()).is_ok_and(|n| n > MAX_BYTES) {
        return Err("the file is too large".to_owned());
    }
    Ok(text)
}

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// Takes a command about keyboard geometries.
    pub(super) fn handle_geometry(&mut self, input: Input) {
        match input {
            Input::ImportGeometry(path, layout) => self.import_geometry(&path, layout.as_deref()),
            Input::SaveGeometry(name, codes) => self.save_geometry(&name, &codes),
            // why: `handle` routes by area, so an input here that no arm takes was sent to the wrong one; it says so rather than vanish
            _ => log::error("an input reached the geometry's handler, which does not take it"),
        }
    }

    fn import_geometry(&mut self, path: &Path, layout: Option<&str>) {
        let text = match read(path) {
            Ok(text) => text,
            Err(reason) => return self.refuse_geometry(&Refusal::Unreadable(reason)),
        };
        match geometry::import(&text, layout) {
            Ok(draft) => {
                let codes = draft.suggest();
                let keys = draft
                    .keys
                    .iter()
                    .zip(&codes)
                    .enumerate()
                    .map(|(at, (key, suggested))| GeometryRow {
                        label: key.describe(at),
                        suggested: *suggested,
                    })
                    .collect();
                let name = draft.name.clone();
                self.geometry_draft = Some(draft);
                (self.emit)(Event::GeometryDraft(Box::new(GeometryDraft { name, keys })));
            }
            Err(Refusal::ChooseLayout(names)) => (self.emit)(Event::GeometryChoose(names)),
            Err(refusal) => self.refuse_geometry(&refusal),
        }
    }

    /// Saves the draft as `name`; a refusal keeps the draft, so the user fixes the codes and saves again.
    fn save_geometry(&mut self, name: &str, codes: &[Option<u16>]) {
        let Some(draft) = &self.geometry_draft else {
            return self.refuse_geometry(&Refusal::NoKeys);
        };
        let layout = match draft.build(name, codes) {
            Ok(layout) => layout,
            Err(refusal) => return self.refuse_geometry(&refusal),
        };
        let library = Library::new(&self.parts.dirs.config);
        match library.save(&layout) {
            Ok(id) => {
                log::info(&format!("saved the keyboard geometry {id}"));
                self.geometry_draft = None;
                self.custom_layouts = None;
                (self.emit)(Event::GeometrySaved(CustomLayout {
                    id,
                    name: layout.name,
                }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.refuse_geometry(&Refusal::NameTaken(layout.name));
            }
            Err(e) => {
                let message = Message::GeometryUnwritable {
                    reason: e.to_string(),
                };
                log::warn(&text::english(&message));
                (self.emit)(Event::GeometryRefused(message));
            }
        }
    }

    fn refuse_geometry(&self, refusal: &Refusal) {
        log::warn(&format!("keyboard geometry: {refusal}"));
        (self.emit)(Event::GeometryRefused(refusal.message()));
    }
}
