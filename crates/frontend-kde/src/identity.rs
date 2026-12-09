//! The About page's data from core's `about` (ADR 0013: no `KAboutData`), in the form `Kirigami.AboutPage` reads: a map
//! of the keys its `aboutData` takes, the people as lists of maps.

// why: cxx-qt makes a boxed constructor for every object, and this one holds two handles, which clippy finds too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one holds two handles"
)]

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use kanata_gui_core::about::{self, Person};
use kanata_gui_core::text::Message;

use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The app's identity and the people behind it: `data` for `Kirigami.AboutPage.aboutData` (a map, which QML reads
        /// as an object), `appId` the name of the app's icon.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QVariant, data, READ, CONSTANT)]
        #[qproperty(QString, app_id, READ, CONSTANT)]
        type AppAbout = super::AppAboutRust;
    }
}

type Map = QMap<QMapPair_QString_QVariant>;

pub struct AppAboutRust {
    data: QVariant,
    app_id: QString,
}

impl Default for AppAboutRust {
    fn default() -> Self {
        Self {
            data: QVariant::from(&data()),
            app_id: QString::from(crate::APP_ID),
        }
    }
}

fn text(s: &str) -> QVariant {
    QVariant::from(&QString::from(s))
}

fn map(entries: &[(&str, QVariant)]) -> Map {
    let mut map = Map::default();
    for (key, value) in entries {
        map.insert_clone(&QString::from(*key), value);
    }
    map
}

fn people(people: &[Person]) -> QVariant {
    let list: QList<QVariant> = people
        .iter()
        .map(|person| {
            QVariant::from(&map(&[
                ("name", text(person.name)),
                ("task", text(&qt(&person.task))),
                ("emailAddress", text("")),
                ("webAddress", text(person.web)),
            ]))
        })
        .collect();
    QVariant::from(&list)
}

fn data() -> Map {
    let license = QVariant::from(&QList::<QVariant>::from_iter([QVariant::from(&map(&[
        ("name", text(about::LICENSE_NAME)),
        ("spdx", text(about::LICENSE)),
        ("text", text(about::LICENSE_TEXT)),
    ]))]));
    map(&[
        ("displayName", text(&qt(&Message::AppTitle))),
        ("productName", text("")),
        ("componentName", text(about::NAME)),
        ("shortDescription", text(&qt(&Message::AppDescription))),
        ("homepage", text("")),
        ("bugAddress", text("")),
        ("version", text(about::VERSION)),
        ("otherText", text("")),
        ("copyrightStatement", text(about::COPYRIGHT)),
        ("desktopFileName", text(crate::APP_ID)),
        ("programLogo", text(crate::APP_ID)),
        ("licenses", license),
        ("authors", people(&about::authors())),
        ("credits", people(&about::credits())),
        ("translators", QVariant::from(&QList::<QVariant>::default())),
    ])
}
