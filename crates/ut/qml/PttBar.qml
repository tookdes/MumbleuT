import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Rectangle {
    id: bar
    objectName: "pttBar"
    property var appRoot
    height: units.gu(8)
    color: "#102027"

    Row {
        anchors.fill: parent
        anchors.margins: units.gu(1)
        spacing: units.gu(1)

        Rectangle {
            id: muteBtn
            objectName: "muteButton"
            width: units.gu(8)
            height: parent.height
            radius: units.gu(0.8)
            color: bar.appRoot && bar.appRoot.selfMute ? "#5a2a2a" : "#1c2a33"
            Label {
                anchors.centerIn: parent
                text: T.tr(bar.appRoot, "闭麦")
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    if (!bar.appRoot) return
                    Api.post("/self/mute", { value: !bar.appRoot.selfMute }, function () {
                        bar.appRoot.refreshState()
                    })
                }
            }
        }

        Rectangle {
            id: pttBtn
            objectName: "pttButton"
            width: parent.width - units.gu(18)
            height: parent.height
            radius: units.gu(0.8)
            color: bar.appRoot && bar.appRoot.ptt ? "#1EB3CD" : "#1c3a44"
            Label {
                anchors.centerIn: parent
                text: T.tr(bar.appRoot, "按住说话")
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels("large")
            }
            MouseArea {
                anchors.fill: parent
                onPressed: {
                    Api.post("/self/ptt", { value: true }, function () {
                        bar.appRoot.refreshState()
                    })
                }
                onReleased: {
                    Api.post("/self/ptt", { value: false }, function () {
                        bar.appRoot.refreshState()
                    })
                }
                onCanceled: {
                    Api.post("/self/ptt", { value: false }, function () {})
                }
            }
        }

        Rectangle {
            id: deafBtn
            objectName: "deafenButton"
            width: units.gu(8)
            height: parent.height
            radius: units.gu(0.8)
            color: bar.appRoot && bar.appRoot.selfDeaf ? "#5a2a2a" : "#1c2a33"
            Label {
                anchors.centerIn: parent
                text: T.tr(bar.appRoot, "闭听")
                color: "#f2f7f8"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    if (!bar.appRoot) return
                    Api.post("/self/deafen", { value: !bar.appRoot.selfDeaf }, function () {
                        bar.appRoot.refreshState()
                    })
                }
            }
        }
    }
}
