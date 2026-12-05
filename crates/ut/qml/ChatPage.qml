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

    Rectangle { anchors.fill: parent; color: "#0b151a" }

    ListView {
        id: log
        objectName: "chatList"
        anchors.top: parent.top
        anchors.topMargin: header.height
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: composer.top
        model: page.appRoot ? page.appRoot.chat : []
        clip: true
        delegate: ListItem {
            height: units.gu(6)
            color: "#0b151a"
            ListItemLayout {
                title.text: modelData.actor || ""
                title.color: "#1EB3CD"
                subtitle.text: modelData.message || ""
                subtitle.color: "#f2f7f8"
            }
        }
    }

    Rectangle {
        id: composer
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: units.gu(7)
        color: "#102027"

        Row {
            anchors.fill: parent
            anchors.margins: units.gu(1)
            spacing: units.gu(1)
            Field {
                id: input
                objectName: "chatInput"
                width: parent.width - units.gu(10)
                placeholderText: T.tr(page.appRoot, "输入消息…")
                onAccepted: page.send()
            }
            Rectangle {
                width: units.gu(8)
                height: parent.height
                radius: units.gu(0.6)
                color: "#1EB3CD"
                Label {
                    anchors.centerIn: parent
                    text: T.tr(page.appRoot, "发送")
                    color: "#0b151a"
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
