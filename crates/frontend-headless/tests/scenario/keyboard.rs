//! The keyboard view as a user sees it: the layout of the settings with every key as its cap says until a preset remaps
//! one, and the keys of the layer kanata is on.

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, KeyboardView, Settings};

use crate::common::Frontend;

const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn keyboard(
    app: &mut Frontend,
    what: &str,
    wanted: impl Fn(&KeyboardView) -> bool,
) -> KeyboardView {
    app.until(what, |e| match e {
        Event::Keyboard(view) if wanted(view) => Some((**view).clone()),
        _ => None,
    })
}

#[test]
fn shows_the_layout_of_the_settings_then_the_preset_kanata_runs() {
    let world = World::new(hold);
    let mut app = Frontend::start(&world);

    // no preset yet: the layout of the settings, nothing remapped
    let first = keyboard(&mut app, "the first keyboard", |_| true);
    assert_eq!((first.keys.len(), first.layer.as_deref()), (104, None));
    assert!(first.keys.iter().all(|k| !k.remapped));
    app.ui.change_settings(Settings {
        layout: Some(LayoutId::Iso60),
        ..Settings::default()
    });
    let sixty = keyboard(&mut app, "the 60% keyboard", |v| v.keys.len() == 62);
    assert!(
        sixty
            .keys
            .iter()
            .all(|k| k.rect.x + k.rect.w <= sixty.width)
    );

    // a preset that makes Caps Lock an Esc, on ISO, is what kanata runs
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("caps", &preset)
        .unwrap();
    app.ui.start_kanata();
    let iso = keyboard(&mut app, "the preset's keyboard", |v| v.keys.len() == 105);
    assert_eq!(iso.layer.as_deref(), Some("base"));
    let caps = iso.keys.iter().find(|k| k.code == KEY_CAPSLOCK).unwrap();
    assert!(caps.remapped && caps.action.is_some());
    assert_eq!(iso.keys.iter().filter(|k| k.remapped).count(), 1);
}
