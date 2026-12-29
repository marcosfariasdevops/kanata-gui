import org.kde.kirigami as Kirigami
import dev.marcosfarias.kanatagui

// kanata's state at the end of a page's toolbar: a button that says it, whose menu starts and stops kanata (ADR 0034). What
// it says and what it offers are the session's.
Kirigami.Action {
    id: state

    required property KanataStatus kanata

    text: state.kanata.unitText
    tooltip: state.kanata.linkText
    icon.name: state.kanata.unitIcon
    displayHint: Kirigami.DisplayHint.KeepVisible

    // what the link to kanata is, to read and not to choose
    Kirigami.Action {
        text: state.kanata.linkText
        enabled: false
    }

    Kirigami.Action {
        objectName: "start"
        text: state.kanata.restarts ? Words.restart : Words.start
        icon.name: state.kanata.restarts ? "view-refresh" : "media-playback-start"
        enabled: state.kanata.canStart
        onTriggered: state.kanata.start()
    }

    Kirigami.Action {
        objectName: "stop"
        text: Words.stop
        icon.name: "media-playback-stop"
        enabled: state.kanata.canStop
        onTriggered: state.kanata.stop()
    }
}
