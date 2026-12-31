// Shown when a recording ends. Nothing is kept until Save or Edit is pressed.
import QtQuick
import Quickshell
import Quickshell.Io

FloatingWindow {
    id: win
    title: "shot-done"
    implicitWidth: 520
    implicitHeight: 116
    color: "transparent"

    readonly property string file: Quickshell.env("SHOT_FILE")
    property string raw: ""
    property bool sure: false
    readonly property color base: pick("workspace_background", "#000000")
    readonly property color ink: pick("text_primary", "#e2e2e2")
    readonly property color dim: pick("text_muted", "#b0b0b0")
    readonly property color red: pick("error", "#fd4663")

    function pick(key, fallback) {
        var m = raw.match(new RegExp("^" + key + " *= *\"#([0-9a-fA-F]{6})", "m"));
        return m ? "#" + m[1] : fallback;
    }
    function done(action) {
        Quickshell.execDetached([Quickshell.env("HOME") + "/.local/bin/shot-record", action, file, name.text]);
        Qt.quit();
    }

    FileView {
        path: Quickshell.env("HOME") + "/.config/umbriel/noctalia.toml"
        blockLoading: true
        onLoaded: win.raw = text()
    }

    component Pill: Rectangle {
        id: pill
        property string text: ""
        property color tint: win.ink
        property bool strong: false
        signal pressed()
        width: label.implicitWidth + 36
        height: 36
        radius: 10
        color: strong ? (area.containsMouse ? Qt.darker(win.ink, 1.12) : win.ink)
                      : Qt.alpha(pill.tint, area.containsMouse ? 0.22 : 0.12)
        Text {
            id: label
            anchors.centerIn: parent
            text: pill.text
            color: pill.strong ? win.base : pill.tint
            font.pixelSize: 15
        }
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: pill.pressed()
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: 16
        color: win.base

        Rectangle {
            x: 14; y: 14
            width: parent.width - 28
            height: 38
            radius: 10
            color: Qt.alpha(win.ink, 0.1)
            TextInput {
                id: name
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: TextInput.AlignVCenter
                clip: true
                focus: true
                maximumLength: 120
                text: win.file.replace(/^.*\//, "").replace(/\.mp4$/, "")
                color: win.ink
                selectionColor: Qt.alpha(win.ink, 0.35)
                selectedTextColor: win.ink
                font.pixelSize: 15
                Component.onCompleted: selectAll()
                onAccepted: win.done("save")
            }
        }
        Pill {
            x: 14; y: 66
            text: win.sure ? "Delete for good?" : "Delete"
            tint: win.red
            onPressed: win.sure ? win.done("delete") : win.sure = true
        }
        Row {
            anchors.right: parent.right
            anchors.rightMargin: 14
            y: 66
            spacing: 10
            Pill { text: "Edit"; onPressed: win.done("edit") }
            Pill { text: "Save"; strong: true; onPressed: win.done("save") }
        }
    }
}
