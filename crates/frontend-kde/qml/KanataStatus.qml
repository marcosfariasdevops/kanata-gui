import dev.marcosfarias.kanatagui

// kanata as every page shows it: the bridge to the session, with what the last start or stop reported when it failed.
Kanata {
    id: status

    // empty when the last start or stop worked, and once the user closed the message
    property string lastError: ""

    onFinished: error => status.lastError = error
}
