use super::*;
use crate::instance::InstanceId;
use crate::presets::Item;
use crate::store::Kind;

fn item(name: &str, active: bool, status: Status) -> Item {
    Item {
        name: name.to_owned(),
        kind: Kind::App,
        status,
        active,
        selected: active,
    }
}

fn list() -> List {
    List {
        items: vec![
            item("home", false, Status::Readable),
            item("work", true, Status::Readable),
            item("new", false, Status::Readable),
            item("broken", false, Status::Invalid("bad".to_owned())),
        ],
        locked: false,
        unapplied: false,
    }
}

fn kept() -> Vec<String> {
    vec!["home".to_owned(), "broken".to_owned()]
}

fn state(run: Run, busy: bool, layer: Option<&str>, presets: &List) -> State {
    State::of(&Facts {
        run,
        busy,
        layer,
        presets,
        kept: &kept(),
        sections: &[],
    })
}

fn presets_of(state: &State) -> Vec<(&str, bool, bool)> {
    state
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Preset {
                name,
                checked,
                enabled,
                ..
            } => Some((name.as_str(), *checked, *enabled)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_running_kanata_shows_the_on_icon_and_its_preset_and_layer() {
    let on = state(Run::On, false, Some("nav"), &list());
    assert_eq!(on.icon, Icon::On);
    assert!(!on.attention);
    assert_eq!(on.title, Message::AppTitle);
    assert_eq!(
        on.description,
        Message::TrayTooltip {
            preset: "work".to_owned(),
            layer: "nav".to_owned()
        }
    );
    assert_eq!(
        on.entries.first(),
        Some(&Entry::Toggle {
            checked: true,
            enabled: true
        })
    );
}

#[test]
fn a_running_kanata_with_no_layer_yet_shows_only_the_preset() {
    let on = state(Run::On, false, None, &list());
    assert_eq!(
        on.description,
        Message::TrayTooltipPreset {
            preset: "work".to_owned()
        }
    );
}

#[test]
fn a_running_kanata_with_no_active_preset_says_that_it_runs() {
    let on = state(Run::On, false, None, &List::default());
    assert_eq!(on.description, Message::UnitRunning);
}

#[test]
fn a_stopped_kanata_shows_the_off_icon_and_an_unchecked_toggle() {
    let off = state(Run::Off, false, None, &list());
    assert_eq!(off.icon, Icon::Off);
    assert!(!off.attention);
    assert_eq!(off.description, Message::UnitStopped);
    assert_eq!(
        off.entries.first(),
        Some(&Entry::Toggle {
            checked: false,
            enabled: true
        })
    );
}

#[test]
fn a_failed_kanata_shows_the_failed_icon_and_asks_for_attention() {
    let failed = state(Run::Failed, false, None, &list());
    assert_eq!(failed.icon, Icon::Failed);
    assert!(failed.attention);
    assert_eq!(failed.description, Message::UnitFailed);
    assert_eq!(
        failed.entries.first(),
        Some(&Entry::Toggle {
            checked: false,
            enabled: true
        })
    );
}

#[test]
fn the_three_icons_are_three_names() {
    let names = [Icon::On.name(), Icon::Off.name(), Icon::Failed.name()];
    assert_ne!(names[0], names[1]);
    assert_ne!(names[1], names[2]);
    assert_ne!(names[0], names[2]);
}

#[test]
fn only_the_active_preset_and_the_kept_readable_ones_are_offered() {
    let on = state(Run::On, false, None, &list());
    // "new" was never kept and "broken" cannot be read
    assert_eq!(
        presets_of(&on),
        vec![("home", false, true), ("work", true, true)]
    );
}

#[test]
fn the_menu_ends_with_open_and_quit() {
    let on = state(Run::On, false, None, &list());
    assert_eq!(
        &on.entries[on.entries.len() - 2..],
        [Entry::Open, Entry::Quit]
    );
    assert_eq!(on.entries[1], Entry::Separator);
}

#[test]
fn with_no_preset_to_offer_the_menu_has_no_empty_group() {
    let none = state(Run::Off, false, None, &List::default());
    assert_eq!(
        none.entries,
        vec![
            Entry::Toggle {
                checked: false,
                enabled: true
            },
            Entry::Separator,
            Entry::Open,
            Entry::Quit
        ]
    );
}

#[test]
fn nothing_is_offered_while_a_job_runs() {
    let busy = state(Run::On, true, None, &list());
    assert_eq!(
        busy.entries.first(),
        Some(&Entry::Toggle {
            checked: true,
            enabled: false
        })
    );
    assert!(presets_of(&busy).iter().all(|(_, _, enabled)| !enabled));
}

#[test]
fn a_locked_list_or_unapplied_changes_disable_the_presets() {
    let mut locked = list();
    locked.locked = true;
    assert!(
        presets_of(&state(Run::On, false, None, &locked))
            .iter()
            .all(|(_, _, enabled)| !enabled)
    );
    let mut unapplied = list();
    unapplied.unapplied = true;
    assert!(
        presets_of(&state(Run::On, false, None, &unapplied))
            .iter()
            .all(|(_, _, enabled)| !enabled)
    );
}

#[test]
fn a_line_says_its_words_or_the_presets_own_name() {
    assert_eq!(
        Entry::Toggle {
            checked: false,
            enabled: true
        }
        .label(),
        Some(Label::Words(Message::TrayRun))
    );
    assert_eq!(Entry::Open.label(), Some(Label::Words(Message::TrayOpen)));
    assert_eq!(Entry::Quit.label(), Some(Label::Words(Message::Quit)));
    assert_eq!(Entry::Separator.label(), None);
    assert_eq!(
        Entry::Preset {
            instance: InstanceId::Default,
            name: "work".to_owned(),
            checked: true,
            enabled: true
        }
        .label(),
        Some(Label::Name("work"))
    );
    assert_eq!(
        Entry::Heading(None).label(),
        Some(Label::Words(Message::InstanceDefault))
    );
}

/// ADR 0029: with keyboards of their own, each instance has a section headed by its keyboard, its own preset checked.
#[test]
fn each_instance_has_its_section() {
    let sections = [
        Section {
            instance: InstanceId::Default,
            keyboard: None,
            active: Some("work".to_owned()),
        },
        Section {
            instance: InstanceId::Keyboard(1),
            keyboard: Some("K2".to_owned()),
            active: Some("home".to_owned()),
        },
    ];
    let state = State::of(&Facts {
        run: Run::On,
        busy: false,
        layer: None,
        presets: &list(),
        kept: &kept(),
        sections: &sections,
    });
    let headings: Vec<&Entry> = state
        .entries
        .iter()
        .filter(|e| matches!(e, Entry::Heading(_)))
        .collect();
    assert_eq!(
        headings,
        [
            &Entry::Heading(None),
            &Entry::Heading(Some("K2".to_owned()))
        ]
    );
    let checked: Vec<(InstanceId, &str)> = state
        .entries
        .iter()
        .filter_map(|e| match e {
            Entry::Preset {
                instance,
                name,
                checked: true,
                ..
            } => Some((*instance, name.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        checked,
        [
            (InstanceId::Default, "work"),
            (InstanceId::Keyboard(1), "home")
        ]
    );
}
