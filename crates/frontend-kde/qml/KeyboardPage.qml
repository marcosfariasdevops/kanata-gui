import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The main page: kanata's connection and its active layer.
Kirigami.ScrollablePage {
    id: page

    required property Kanata kanata

    title: Words.pageKeyboard

    Kirigami.FormLayout {
        Controls.Label {
            Kirigami.FormData.label: Words.labelConnection
            text: page.kanata.linkText
        }

        Controls.Label {
            Kirigami.FormData.label: Words.labelLayer
            text: page.kanata.layer
        }
    }
}
