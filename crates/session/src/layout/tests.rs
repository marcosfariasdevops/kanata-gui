//! The D-Bus sources against a private bus: fake services serve `org.kde.keyboard`, the portal and locale1, so what the
//! sources read and what they ignore is the one the ADR asks for. Needs `dbus-daemon`, which the CI image has.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::xkb::Names;
use zbus::{Connection, OwnedVariant, Variant, block_on, connection, interface};

use super::{Chain, Found, GnomeSource, KdeSource, LayoutSource, Source, SystemDefaultSource};
use super::{gnome, kde, locale1};

const SLOW: Duration = Duration::from_secs(5);

fn names(layout: &str, variant: &str) -> Names {
    Names::new(layout, variant)
}

/// What KDE says of its layout `layout` when kxkbrc is read: the model and options are the file's.
fn with_kxkbrc(layout: &str, variant: &str) -> Names {
    let mut names = names(layout, variant);
    "pc104".clone_into(&mut names.model);
    "caps:escape,compose:ralt".clone_into(&mut names.options);
    names
}

fn kde_list() -> Vec<(String, String, String)> {
    ["pt", "br"]
        .iter()
        .map(|s| ((*s).to_owned(), String::new(), String::new()))
        .collect()
}

const KXKBRC: &str = "[Layout]\nDisplayNames=,\nLayoutList=pt,br\nModel=pc104\nOptions=caps:escape,compose:ralt\nUse=true\nVariantList=,thinkpad\n";

#[test]
fn kde_takes_the_variant_model_and_options_from_kxkbrc_by_position() {
    let found = kde::names(&kde_list(), 1, Some(KXKBRC)).unwrap();
    assert_eq!(found.layout, "br");
    assert_eq!(found.variant, "thinkpad");
    assert_eq!(found.model, "pc104");
    assert_eq!(found.options, "caps:escape,compose:ralt");
    assert_eq!(
        kde::names(&kde_list(), 0, Some(KXKBRC)).unwrap().variant,
        ""
    );
}

#[test]
fn kde_uses_the_bus_alone_when_kxkbrc_is_missing_unused_or_disagrees() {
    let bus_only = Some(names("br", ""));
    assert_eq!(kde::names(&kde_list(), 1, None), bus_only);
    let unused = KXKBRC.replace("Use=true", "Use=false");
    assert_eq!(kde::names(&kde_list(), 1, Some(&unused)), bus_only);
    let other = KXKBRC.replace("LayoutList=pt,br", "LayoutList=pt,de");
    assert_eq!(kde::names(&kde_list(), 1, Some(&other)), bus_only);
    // a group of another name is not the layouts'
    let wrong = KXKBRC.replace("[Layout]", "[Other]");
    assert_eq!(kde::names(&kde_list(), 1, Some(&wrong)), bus_only);
    assert_eq!(kde::names(&kde_list(), 2, Some(KXKBRC)), None);
}

fn settings(entries: &[(&str, Variant<'_>)]) -> HashMap<String, OwnedVariant> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.try_to_owned().unwrap()))
        .collect()
}

fn sources(list: &[(&str, &str)]) -> Variant<'static> {
    Variant::new(
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect::<Vec<_>>(),
    )
}

#[test]
fn gnome_takes_the_first_recent_source_that_is_still_listed() {
    let all = settings(&[
        ("sources", sources(&[("xkb", "us"), ("xkb", "br+abnt2")])),
        (
            "mru-sources",
            sources(&[("xkb", "de"), ("xkb", "br+abnt2"), ("xkb", "us")]),
        ),
        ("xkb-model", Variant::new("pc105".to_owned())),
        (
            "xkb-options",
            Variant::new(vec!["caps:escape".to_owned(), "compose:ralt".to_owned()]),
        ),
    ]);
    let found = gnome::names(&all).unwrap();
    assert_eq!(
        (found.layout.as_str(), found.variant.as_str()),
        ("br", "abnt2")
    );
    assert_eq!(found.model, "pc105");
    assert_eq!(found.options, "caps:escape,compose:ralt");
}

#[test]
fn gnome_falls_back_to_the_first_source_and_has_none_for_an_engine_or_an_empty_list() {
    let only = settings(&[("sources", sources(&[("xkb", "fr"), ("xkb", "us")]))]);
    assert_eq!(gnome::names(&only), Some(names("fr", "")));
    let engine = settings(&[("sources", sources(&[("ibus", "anthy"), ("xkb", "us")]))]);
    assert_eq!(gnome::names(&engine), None);
    assert_eq!(gnome::names(&settings(&[("sources", sources(&[]))])), None);
    assert_eq!(gnome::names(&settings(&[])), None);
}

#[test]
fn locale1_takes_the_first_of_each_list() {
    let found = locale1::names("br,us", "thinkpad,", "pc105", "caps:escape").unwrap();
    assert_eq!(
        (
            found.layout.as_str(),
            found.variant.as_str(),
            found.model.as_str()
        ),
        ("br", "thinkpad", "pc105")
    );
    assert_eq!(found.options, "caps:escape");
    assert_eq!(locale1::names("", "", "", ""), None);
}

/// A `dbus-daemon` of its own, killed with the value.
struct PrivateBus {
    daemon: Child,
    address: String,
}

impl PrivateBus {
    fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is in the CI image");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().expect("piped"))
            .read_line(&mut address)
            .expect("the daemon prints its address");
        Self {
            daemon,
            address: address.trim().to_owned(),
        }
    }

    fn address(&self) -> BusAddress {
        BusAddress::Address(self.address.clone())
    }

    /// A connection that owns `name` and serves `object` at `path`.
    fn serve<T: zbus::object_server::Interface>(
        &self,
        name: &str,
        path: &str,
        object: T,
    ) -> Connection {
        block_on(async {
            connection::Builder::address(self.address.as_str())
                .name(name.to_owned())
                .serve_at(path.to_owned(), object)
                .build()
                .await
                .expect("the service starts")
        })
    }

    fn stranger(&self) -> Connection {
        block_on(async {
            connection::Builder::address(self.address.as_str())
                .build()
                .await
                .unwrap()
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn emit<B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType>(
    conn: &Connection,
    path: &str,
    interface: &str,
    signal: &str,
    body: &B,
) {
    block_on(conn.emit_signal(
        None::<&str>,
        path.to_owned(),
        interface.to_owned(),
        signal.to_owned(),
        body,
    ))
    .unwrap();
}

/// Waits until `source` says `want`.
fn becomes(source: &dyn LayoutSource, want: Option<&Names>) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let got = source.active().map(|f| f.names);
        if got.as_ref() == want {
            return;
        }
        assert!(
            Instant::now() < until,
            "wanted {want:?}, the source says {got:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// That `source` still says `names` after a while.
fn stays(source: &dyn LayoutSource, names: &Names) {
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(source.active().map(|f| f.names).as_ref(), Some(names));
}

struct FakeKde {
    index: Arc<AtomicU32>,
    delay: Duration,
}

#[interface(name = "org.kde.KeyboardLayouts")]
impl FakeKde {
    #[zbus(name = "getLayout")]
    fn get_layout(&self) -> u32 {
        std::thread::sleep(self.delay);
        self.index.load(Ordering::SeqCst)
    }

    #[zbus(name = "getLayoutsList")]
    #[expect(clippy::unused_self, reason = "a method of an interface takes &self")]
    fn get_layouts_list(&self) -> Vec<(String, String, String)> {
        kde_list()
    }
}

fn kxkbrc_file(dir: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "kanata-gui-layout-test-{}-{dir}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("kxkbrc");
    std::fs::write(&file, KXKBRC).unwrap();
    file
}

#[test]
fn kde_follows_the_layout_and_the_owner_alone() {
    let bus = PrivateBus::start();
    let index = Arc::new(AtomicU32::new(0));
    let owner = bus.serve(
        "org.kde.keyboard",
        "/Layouts",
        FakeKde {
            index: index.clone(),
            delay: Duration::ZERO,
        },
    );
    let source = KdeSource::on(bus.address(), kxkbrc_file("follow"), SLOW);
    becomes(&source, Some(&with_kxkbrc("pt", "")));
    assert_eq!(source.active().unwrap().source, Source::Kde);

    // the service changes its mind and a stranger announces it: the announcement counts for nothing
    index.store(1, Ordering::SeqCst);
    let stranger = bus.stranger();
    emit(
        &stranger,
        "/Layouts",
        "org.kde.KeyboardLayouts",
        "layoutChanged",
        &(1u32,),
    );
    stays(&source, &with_kxkbrc("pt", ""));

    emit(
        &owner,
        "/Layouts",
        "org.kde.KeyboardLayouts",
        "layoutChanged",
        &(1u32,),
    );
    becomes(&source, Some(&with_kxkbrc("br", "thinkpad")));
}

#[test]
fn kde_is_absent_until_its_name_has_an_owner_and_again_when_it_goes() {
    let bus = PrivateBus::start();
    let source = KdeSource::on(bus.address(), kxkbrc_file("owner"), SLOW);
    source.settle(Duration::from_secs(5));
    assert_eq!(source.active(), None);

    let owner = bus.serve(
        "org.kde.keyboard",
        "/Layouts",
        FakeKde {
            index: Arc::new(AtomicU32::new(1)),
            delay: Duration::ZERO,
        },
    );
    becomes(&source, Some(&with_kxkbrc("br", "thinkpad")));
    drop(owner);
    becomes(&source, None);
}

#[test]
fn a_source_that_answers_too_late_is_absent() {
    let bus = PrivateBus::start();
    let _owner = bus.serve(
        "org.kde.keyboard",
        "/Layouts",
        FakeKde {
            index: Arc::new(AtomicU32::new(0)),
            delay: Duration::from_millis(1500),
        },
    );
    let source = KdeSource::on(
        bus.address(),
        kxkbrc_file("slow"),
        Duration::from_millis(300),
    );
    source.settle(Duration::from_secs(5));
    assert_eq!(source.active(), None);
}

struct FakePortal {
    state: Arc<Mutex<HashMap<String, OwnedVariant>>>,
}

#[interface(name = "org.freedesktop.portal.Settings")]
impl FakePortal {
    fn read_all(&self, namespaces: Vec<String>) -> HashMap<String, HashMap<String, OwnedVariant>> {
        let [namespace] = <[String; 1]>::try_from(namespaces).expect("one namespace");
        assert_eq!(namespace, "org.gnome.desktop.input-sources");
        let state = self.state.lock().unwrap();
        let copy = state
            .iter()
            .map(|(k, v)| (k.clone(), v.try_clone().unwrap()))
            .collect();
        HashMap::from([("org.gnome.desktop.input-sources".to_owned(), copy)])
    }
}

#[test]
fn gnome_follows_the_portal_and_the_owner_alone() {
    let bus = PrivateBus::start();
    let state = Arc::new(Mutex::new(settings(&[(
        "sources",
        sources(&[("xkb", "us"), ("xkb", "de+nodeadkeys")]),
    )])));
    let owner = bus.serve(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        FakePortal {
            state: state.clone(),
        },
    );
    let source = GnomeSource::on(bus.address(), SLOW);
    becomes(&source, Some(&names("us", "")));
    assert_eq!(source.active().unwrap().source, Source::Gnome);

    *state.lock().unwrap() = settings(&[
        (
            "sources",
            sources(&[("xkb", "us"), ("xkb", "de+nodeadkeys")]),
        ),
        ("mru-sources", sources(&[("xkb", "de+nodeadkeys")])),
    ]);
    let body = (
        "org.gnome.desktop.input-sources",
        "mru-sources",
        Variant::new(0u8),
    );
    let path = "/org/freedesktop/portal/desktop";
    let interface = "org.freedesktop.portal.Settings";
    emit(&bus.stranger(), path, interface, "SettingChanged", &body);
    stays(&source, &names("us", ""));
    // the owner's change of another namespace is not ours either
    emit(
        &owner,
        path,
        interface,
        "SettingChanged",
        &("org.gnome.desktop.interface", "x", Variant::new(0u8)),
    );
    stays(&source, &names("us", ""));

    emit(&owner, path, interface, "SettingChanged", &body);
    becomes(&source, Some(&names("de", "nodeadkeys")));
}

struct FakeLocale1 {
    layout: Arc<Mutex<String>>,
}

#[interface(name = "org.freedesktop.locale1")]
impl FakeLocale1 {
    #[zbus(property, name = "X11Layout")]
    fn x11_layout(&self) -> String {
        self.layout.lock().unwrap().clone()
    }

    #[zbus(property, name = "X11Variant")]
    #[expect(clippy::unused_self, reason = "a method of an interface takes &self")]
    fn x11_variant(&self) -> String {
        "thinkpad,".to_owned()
    }

    #[zbus(property, name = "X11Model")]
    #[expect(clippy::unused_self, reason = "a method of an interface takes &self")]
    fn x11_model(&self) -> String {
        "pc105".to_owned()
    }

    #[zbus(property, name = "X11Options")]
    #[expect(clippy::unused_self, reason = "a method of an interface takes &self")]
    fn x11_options(&self) -> String {
        String::new()
    }
}

#[test]
fn locale1_follows_its_properties_and_the_owner_alone() {
    let bus = PrivateBus::start();
    let layout = Arc::new(Mutex::new("br,us".to_owned()));
    let owner = bus.serve(
        "org.freedesktop.locale1",
        "/org/freedesktop/locale1",
        FakeLocale1 {
            layout: layout.clone(),
        },
    );
    let source = SystemDefaultSource::on(bus.address(), SLOW);
    let mut first = names("br", "thinkpad");
    first.model = "pc105".to_owned();
    becomes(&source, Some(&first.clone()));
    assert_eq!(source.active().unwrap().source, Source::SystemDefault);

    *layout.lock().unwrap() = "de".to_owned();
    let path = "/org/freedesktop/locale1";
    let announce = |conn: &Connection| {
        emit(
            conn,
            path,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(
                "org.freedesktop.locale1",
                HashMap::<String, Variant<'_>>::new(),
                vec!["X11Layout"],
            ),
        );
    };
    announce(&bus.stranger());
    stays(&source, &first);
    announce(&owner);
    let mut second = names("de", "thinkpad");
    second.model = "pc105".to_owned();
    becomes(&source, Some(&second));
}

#[test]
fn the_chain_takes_the_first_source_with_an_answer() {
    let bus = PrivateBus::start();
    let _locale = bus.serve(
        "org.freedesktop.locale1",
        "/org/freedesktop/locale1",
        FakeLocale1 {
            layout: Arc::new(Mutex::new("br".to_owned())),
        },
    );
    let kde = KdeSource::on(bus.address(), kxkbrc_file("chain"), SLOW);
    let system = SystemDefaultSource::on(bus.address(), SLOW);
    kde.settle(Duration::from_secs(5));
    system.settle(Duration::from_secs(5));
    let chain = Chain(vec![Box::new(kde), Box::new(system)]);
    let Found { source, names } = chain.active().unwrap();
    assert_eq!(source, Source::SystemDefault);
    assert_eq!(names.layout, "br");
}

#[test]
fn a_bus_that_cannot_be_reached_is_absent() {
    let source = GnomeSource::on(
        BusAddress::Address("unix:path=/nonexistent/bus".to_owned()),
        SLOW,
    );
    source.settle(Duration::from_secs(5));
    assert_eq!(source.active(), None);
}

#[test]
fn only_a_source_that_is_not_the_desktops_own_has_a_note() {
    assert_eq!(Source::Kde.note(), None);
    assert_eq!(Source::Gnome.note(), None);
    assert!(Source::SystemDefault.note().is_some());
    assert!(Source::Fallback.note().is_some());
}
