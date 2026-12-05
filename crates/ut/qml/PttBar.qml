import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

// Bottom voice bar. In "vad" mode the microphone is always open and the
// centre panel is a status readout; in "ptt" mode it is a hold-to-talk pad.
Rectangle {
    id: bar
    objectName: "pttBar"
    property var appRoot

    readonly property string mode: appRoot && appRoot.pttMode ? appRoot.pttMode : "ptt"
    readonly property bool talking: appRoot ? !!appRoot.selfTalking : false
    readonly property bool muted: appRoot ? !!appRoot.selfMute : false
    readonly property bool deafened: appRoot ? !!appRoot.selfDeaf : false

    height: units.gu(8)
    color: "#102027"

    Row {
        anchors.fill: parent
        anchors.margins: units.gu(1)
        spacing: units.gu(1)

        // ---- mute toggle ----
        Rectangle {
            id: muteBtn
            objectName: "muteButton"
            width: units.gu(9)
            height: parent.height
            radius: units.gu(0.8)
            color: bar.muted ? "#5a2a2a" : "#1c2a33"
            Label {
                anchors.centerIn: parent
                text: bar.muted ? T.tr(bar.appRoot, "开麦") : T.tr(bar.appRoot, "闭麦")
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    if (!bar.appRoot) return
                    Api.post("/self/mute", { value: !bar.muted }, function () {
                        bar.appRoot.refreshState()
                    })
                }
            }
        }

        // ---- centre: status (vad) or hold-to-talk (ptt) ----
        Rectangle {
            id: center
            objectName: "voiceControl"
            width: parent.width - units.gu(20)
            height: parent.height
            radius: units.gu(0.8)
            color: {
                if (bar.muted) return "#3a2323"
                if (bar.mode === "vad") return bar.talking ? "#1EB3CD" : "#14343d"
                return (bar.appRoot && bar.appRoot.ptt) ? "#1EB3CD" : "#1c3a44"
            }
            Label {
                objectName: "voiceControlLabel"
                anchors.centerIn: parent
                width: parent.width - units.gu(2)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels(bar.mode === "vad" ? "small" : "large")
                text: {
                    if (bar.muted) return T.tr(bar.appRoot, "麦克风已关闭")
                    if (bar.mode === "vad") {
                        return bar.talking
                                ? T.tr(bar.appRoot, "正在说话…")
                                : T.tr(bar.appRoot, "语音激活 · 麦克风常开")
                    }
                    return (bar.appRoot && bar.appRoot.ptt)
                            ? T.tr(bar.appRoot, "正在说话…")
                            : T.tr(bar.appRoot, "按住说话")
                }
            }
            MouseArea {
                objectName: "pttArea"
                anchors.fill: parent
                enabled: bar.mode !== "vad" && !bar.muted
                onPressed: {
                    if (bar.mode === "vad" || bar.muted) return
                    Api.post("/self/ptt", { value: true }, function () { bar.appRoot.refreshState() })
                }
                onReleased: {
                    if (bar.mode === "vad" || bar.muted) return
                    Api.post("/self/ptt", { value: false }, function () { bar.appRoot.refreshState() })
                }
                onCanceled: {
                    if (bar.mode === "vad" || bar.muted) return
                    Api.post("/self/ptt", { value: false }, function () {})
                }
            }
        }

        // ---- deafen toggle ----
        Rectangle {
            id: deafBtn
            objectName: "deafenButton"
            width: units.gu(9)
            height: parent.height
            radius: units.gu(0.8)
            color: bar.deafened ? "#5a2a2a" : "#1c2a33"
            Label {
                anchors.centerIn: parent
                text: bar.deafened ? T.tr(bar.appRoot, "开听") : T.tr(bar.appRoot, "闭听")
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    if (!bar.appRoot) return
                    Api.post("/self/deafen", { value: !bar.deafened }, function () {
                        bar.appRoot.refreshState()
                    })
                }
            }
        }
    }
}
