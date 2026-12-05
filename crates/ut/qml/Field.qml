import QtQuick 2.4
import Ubuntu.Components 1.3

// UITK TextField segfaults under offscreen/minimal QPA (OSK handler).
// Plain TextInput is safe on the device but still SIGSEGVs when a PageStack
// deactivates it headlessly, so offscreen runs render a Label instead.
FocusScope {
    id: field

    property string placeholderText: ""
    property bool darkMode: true
    property bool readOnly: false
    property bool echoPassword: false
    property int fontPixelSize: FontUtils.sizeToPixels("medium")
    property string text: ""
    readonly property bool headless: Qt.platform.pluginName === "offscreen"
                                     || Qt.platform.pluginName === "minimal"
    signal accepted()

    height: units.gu(4.5)
    activeFocusOnTab: !field.headless

    Rectangle {
        anchors.fill: parent
        radius: units.gu(0.5)
        color: field.darkMode ? "#1c2a33" : "#ffffff"
        border.width: inputLoader.item && inputLoader.item.activeFocus ? units.dp(2) : units.dp(1)
        border.color: inputLoader.item && inputLoader.item.activeFocus ? "#1EB3CD" : (field.darkMode ? "#3a4d58" : "#c8c8c8")
    }

    Loader {
        id: inputLoader
        anchors.fill: parent
        anchors.margins: units.gu(1)
        sourceComponent: field.headless ? labelComp : inputComp
    }

    Component {
        id: inputComp
        TextInput {
            verticalAlignment: TextInput.AlignVCenter
            readOnly: field.readOnly
            echoMode: field.echoPassword ? TextInput.Password : TextInput.Normal
            color: field.darkMode ? "#f2f7f8" : "#111111"
            font.pixelSize: field.fontPixelSize
            selectByMouse: true
            clip: true
            text: field.text
            onTextChanged: field.text = text
            onAccepted: field.accepted()
            Text {
                anchors.fill: parent
                verticalAlignment: Text.AlignVCenter
                visible: parent.text.length === 0 && !parent.activeFocus
                color: field.darkMode ? "#7f93a0" : "#888888"
                font.pixelSize: parent.font.pixelSize
                text: field.placeholderText
                elide: Text.ElideRight
            }
        }
    }

    Component {
        id: labelComp
        Text {
            verticalAlignment: Text.AlignVCenter
            color: field.text.length ? (field.darkMode ? "#f2f7f8" : "#111111") : (field.darkMode ? "#7f93a0" : "#888888")
            font.pixelSize: field.fontPixelSize
            elide: Text.ElideRight
            text: field.text.length ? field.text : field.placeholderText
        }
    }
}
