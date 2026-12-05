import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

// Bottom voice control bar supporting three transmit modes:
// - ptt: hold center pad to transmit
// - vad: mic monitors input, transmits when voice is detected; tap center to toggle mute
// - continuous: mic transmits continuously while unmuted; tap center to toggle mute
Rectangle {
    id: bar
    objectName: "pttBar"
    property var appRoot

    readonly property string mode: appRoot && appRoot.pttMode ? appRoot.pttMode : "ptt"
    readonly property bool talking: appRoot ? !!appRoot.selfTalking : false
    readonly property bool pttDown: appRoot ? !!appRoot.ptt : false
    readonly property bool muted: appRoot ? !!appRoot.selfMute : false
    readonly property bool deafened: appRoot ? !!appRoot.selfDeaf : false
    readonly property bool transmitting: !muted && (mode === "ptt" ? pttDown : (mode === "continuous" || talking))

    height: units.gu(9)
    color: "#151f27"

    Rectangle {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: units.dp(1)
        color: "#233340"
    }

    function toggleMute() {
        if (!bar.appRoot) return
        Api.post("/self/mute", { value: !bar.muted }, function () {
            bar.appRoot.refreshState()
        })
    }

    function toggleDeafen() {
        if (!bar.appRoot) return
        Api.post("/self/deafen", { value: !bar.deafened }, function () {
            bar.appRoot.refreshState()
        })
    }

    Row {
        anchors.fill: parent
        anchors.leftMargin: units.gu(1.5)
        anchors.rightMargin: units.gu(1.5)
        anchors.topMargin: units.gu(1.2)
        anchors.bottomMargin: units.gu(1.2)
        spacing: units.gu(1.2)

        // ---- mute toggle ----
        Rectangle {
            id: muteBtn
            objectName: "muteButton"
            width: units.gu(9.5)
            height: parent.height
            radius: units.gu(1)
            color: bar.muted ? "#3b1d21" : "#1c2a35"
            border.width: units.dp(1)
            border.color: bar.muted ? "#8c3b40" : "#2b3e4d"

            Column {
                anchors.centerIn: parent
                spacing: units.gu(0.4)
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: units.gu(0.9)
                    height: units.gu(0.9)
                    radius: width / 2
                    color: bar.muted ? "#e06c75" : "#6f8796"
                }
                Label {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: bar.muted ? T.tr(bar.appRoot, "已闭麦") : T.tr(bar.appRoot, "闭麦")
                    color: bar.muted ? "#f5bcbc" : "#dce6ec"
                    font.pixelSize: FontUtils.sizeToPixels("small")
                }
            }
            MouseArea {
                anchors.fill: parent
                onClicked: bar.toggleMute()
            }
        }

        // ---- centre: hold-to-talk (ptt) or live status & mute toggle (vad / continuous) ----
        Rectangle {
            id: center
            objectName: "voiceControl"
            width: parent.width - units.gu(21.4)
            height: parent.height
            radius: units.gu(1)
            color: {
                if (bar.muted) return "#261b1e"
                if (bar.mode === "ptt") return bar.pttDown ? "#22b8cf" : "#16303b"
                if (bar.mode === "continuous") return "#13362c"
                return bar.talking ? "#164652" : "#182732"
            }
            border.width: units.dp(1.5)
            border.color: {
                if (bar.muted) return "#6b3136"
                if (bar.mode === "ptt") return bar.pttDown ? "#4cd3e8" : "#2a5666"
                if (bar.mode === "continuous") return "#2bbf8a"
                return bar.talking ? "#22b8cf" : "#2b3e4d"
            }

            Column {
                anchors.centerIn: parent
                width: parent.width - units.gu(2)
                spacing: units.gu(0.25)

                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: units.gu(0.8)

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: units.gu(1)
                        height: units.gu(1)
                        radius: width / 2
                        visible: !bar.muted && bar.mode !== "ptt"
                        color: {
                            if (bar.mode === "continuous") return "#2bbf8a"
                            return bar.talking ? "#22b8cf" : "#5e7686"
                        }
                    }

                    Label {
                        id: primaryLabel
                        objectName: "voiceControlLabel"
                        anchors.verticalCenter: parent.verticalCenter
                        color: (!bar.muted && bar.mode === "ptt" && bar.pttDown) ? "#0b1419" : "#edf2f5"
                        font.bold: true
                        font.pixelSize: FontUtils.sizeToPixels(bar.mode === "ptt" && !bar.muted ? "medium" : "small")
                        text: {
                            if (bar.muted) return T.tr(bar.appRoot, "已闭麦")
                            if (bar.mode === "ptt") {
                                return bar.pttDown
                                        ? T.tr(bar.appRoot, "正在发送…")
                                        : T.tr(bar.appRoot, "按住说话")
                            }
                            if (bar.mode === "continuous") {
                                return T.tr(bar.appRoot, "持续发送中")
                            }
                            return bar.talking
                                    ? T.tr(bar.appRoot, "语音激活") + " · " + T.tr(bar.appRoot, "正在发送…")
                                    : T.tr(bar.appRoot, "语音激活") + " · " + T.tr(bar.appRoot, "等待说话")
                        }
                    }
                }

                Label {
                    anchors.horizontalCenter: parent.horizontalCenter
                    color: (!bar.muted && bar.mode === "ptt" && bar.pttDown) ? "#10323c" : "#8ba0ae"
                    font.pixelSize: FontUtils.sizeToPixels("x-small")
                    text: {
                        if (bar.muted) return T.tr(bar.appRoot, "点击开麦")
                        if (bar.mode === "ptt") {
                            return bar.pttDown
                                    ? T.tr(bar.appRoot, "松开停止")
                                    : T.tr(bar.appRoot, "按键说话")
                        }
                        return T.tr(bar.appRoot, "点击闭麦")
                    }
                }
            }

            MouseArea {
                objectName: "pttArea"
                anchors.fill: parent
                enabled: bar.mode === "ptt" && !bar.muted
                onPressed: {
                    if (bar.mode !== "ptt" || bar.muted) return
                    Api.post("/self/ptt", { value: true }, function () { bar.appRoot.refreshState() })
                }
                onReleased: {
                    if (bar.mode !== "ptt" || bar.muted) return
                    Api.post("/self/ptt", { value: false }, function () { bar.appRoot.refreshState() })
                }
                onCanceled: {
                    if (bar.mode !== "ptt" || bar.muted) return
                    Api.post("/self/ptt", { value: false }, function () {})
                }
            }

            MouseArea {
                objectName: "voiceToggleArea"
                anchors.fill: parent
                enabled: bar.muted || bar.mode !== "ptt"
                onClicked: bar.toggleMute()
            }
        }

        // ---- deafen toggle ----
        Rectangle {
            id: deafBtn
            objectName: "deafenButton"
            width: units.gu(9.5)
            height: parent.height
            radius: units.gu(1)
            color: bar.deafened ? "#3b1d21" : "#1c2a35"
            border.width: units.dp(1)
            border.color: bar.deafened ? "#8c3b40" : "#2b3e4d"

            Column {
                anchors.centerIn: parent
                spacing: units.gu(0.4)
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: units.gu(0.9)
                    height: units.gu(0.9)
                    radius: width / 2
                    color: bar.deafened ? "#e06c75" : "#6f8796"
                }
                Label {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: bar.deafened ? T.tr(bar.appRoot, "已闭听") : T.tr(bar.appRoot, "闭听")
                    color: bar.deafened ? "#f5bcbc" : "#dce6ec"
                    font.pixelSize: FontUtils.sizeToPixels("small")
                }
            }
            MouseArea {
                anchors.fill: parent
                onClicked: bar.toggleDeafen()
            }
        }
    }
}
