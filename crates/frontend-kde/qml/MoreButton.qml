import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// The button that opens the menu of a row's or a layer's other actions, so that two controls at most show beside it.
Controls.ToolButton {
    id: button

    default property alias items: menu.contentData

    text: Words.moreActions
    icon.name: "overflow-menu"
    display: Controls.AbstractButton.IconOnly
    down: menu.visible || pressed
    Accessible.role: Accessible.ButtonMenu

    Controls.ToolTip.text: text
    Controls.ToolTip.visible: hovered && !menu.visible
    Controls.ToolTip.delay: Kirigami.Units.toolTipDelay

    onClicked: menu.popup(button, 0, button.height)

    Controls.Menu {
        id: menu
    }
}
