import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "chatPage"
    property var appRoot

    header: PageHeader {
        id: header
        title: T.tr(page.appRoot, "聊天")
    }

    function send() {
        var text = input.text
        if (!text || text.trim().length === 0) return
        Api.post("/chat", { message: text }, function () {
            input.text = ""
            page.appRoot.refreshState()
        })
    }

    function formatTime(ts) {
        if (!ts) return ""
        var d = new Date(ts * 1000)
        var h = d.getHours()
        var m = d.getMinutes()
        return (h < 10 ? "0" : "") + h + ":" + (m < 10 ? "0" : "") + m
    }

    Rectangle { anchors.fill: parent; color: "#0d1318" }

    Label {
        anchors.centerIn: parent
        visible: !page.appRoot || !page.appRoot.chat || page.appRoot.chat.length === 0
        color: "#6f8796"
        font.pixelSize: FontUtils.sizeToPixels("small")
        text: T.tr(page.appRoot, "暂无聊天记录")
    }

    ListView {
        id: log
        objectName: "chatList"
        anchors.top: parent.top
        anchors.topMargin: header.height + units.gu(1)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: composer.top
        anchors.bottomMargin: units.gu(0.5)
        model: page.appRoot ? page.appRoot.chat : []
        clip: true
        spacing: units.gu(1)

        delegate: Item {
            width: log.width
            height: bubble.height

            Rectangle {
                id: bubble
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: units.gu(1.5)
                anchors.rightMargin: units.gu(1.5)
                height: msgCol.implicitHeight + units.gu(2)
                radius: units.gu(0.9)
                color: "#151f27"
                border.width: units.dp(1)
                border.color: "#233340"

                Column {
                    id: msgCol
                    anchors.fill: parent
                    anchors.margins: units.gu(1)
                    spacing: units.gu(0.4)

                    Item {
                        width: parent.width
                        height: actorLbl.implicitHeight
                        Label {
                            id: actorLbl
                            anchors.left: parent.left
                            text: modelData.actor || ""
                            color: "#22b8cf"
                            font.bold: true
                            font.pixelSize: FontUtils.sizeToPixels("small")
                        }
                        Label {
                            anchors.right: parent.right
                            text: page.formatTime(modelData.ts)
                            color: "#6f8796"
                            font.pixelSize: FontUtils.sizeToPixels("x-small")
                        }
                    }

                    Label {
                        width: parent.width
                        wrapMode: Text.WordWrap
                        text: modelData.message || ""
                        color: "#edf2f5"
                        font.pixelSize: FontUtils.sizeToPixels("small")
                    }
                }
            }
        }
    }

    Rectangle {
        id: composer
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: units.gu(7.4)
        color: "#151f27"

        Rectangle {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            height: units.dp(1)
            color: "#233340"
        }

        Row {
            anchors.fill: parent
            anchors.leftMargin: units.gu(1.5)
            anchors.rightMargin: units.gu(1.5)
            anchors.topMargin: units.gu(1.2)
            anchors.bottomMargin: units.gu(1.2)
            spacing: units.gu(1)

            Field {
                id: input
                objectName: "chatInput"
                width: parent.width - units.gu(9.5)
                height: parent.height
                placeholderText: T.tr(page.appRoot, "输入消息…")
                onAccepted: page.send()
            }
            Rectangle {
                width: units.gu(8.5)
                height: parent.height
                radius: units.gu(0.8)
                color: "#22b8cf"
                Label {
                    anchors.centerIn: parent
                    text: T.tr(page.appRoot, "发送")
                    color: "#0b1419"
                    font.bold: true
                    font.pixelSize: FontUtils.sizeToPixels("small")
                }
                MouseArea {
                    objectName: "sendChatButton"
                    anchors.fill: parent
                    onClicked: page.send()
                }
            }
        }
    }
}
