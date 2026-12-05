import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "homePage"
    property var appRoot

    header: PageHeader {
        id: header
        title: T.tr(page.appRoot, "服务器")
        trailingActionBar.actions: [
            Action {
                objectName: "addServerAction"
                text: T.tr(page.appRoot, "添加服务器")
                iconName: "add"
                onTriggered: page.appRoot.showServerEdit("")
            },
            Action {
                objectName: "settingsAction"
                text: T.tr(page.appRoot, "设置")
                iconName: "settings"
                onTriggered: page.appRoot.showSettings()
            }
        ]
    }

    Rectangle {
        anchors.fill: parent
        color: "#0d1318"
    }

    Column {
        anchors.centerIn: parent
        width: parent.width - units.gu(6)
        spacing: units.gu(1)
        visible: page.appRoot && page.appRoot.servers.length === 0

        Label {
            objectName: "emptyServersLabel"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            color: "#edf2f5"
            font.bold: true
            font.pixelSize: FontUtils.sizeToPixels("large")
            text: T.tr(page.appRoot, "暂无服务器")
        }
        Label {
            width: parent.width
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            color: "#8ba0ae"
            font.pixelSize: FontUtils.sizeToPixels("small")
            text: T.tr(page.appRoot, "点右上角 + 添加一台 Murmur 服务器。")
        }
    }

    ListView {
        id: list
        objectName: "serverList"
        anchors.top: parent.top
        anchors.topMargin: header.height + units.gu(1)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: swipeHint.top
        model: page.appRoot ? page.appRoot.servers : []
        clip: true
        spacing: units.gu(1)

        delegate: ListItem {
            height: units.gu(8.6)
            color: "transparent"
            divider.visible: false
            leadingActions: ListItemActions {
                actions: [
                    Action {
                        iconName: "delete"
                        text: T.tr(page.appRoot, "删除")
                        onTriggered: {
                            Api.del("/servers/" + encodeURIComponent(modelData.id), function () {
                                page.appRoot.loadServers()
                            })
                        }
                    }
                ]
            }
            trailingActions: ListItemActions {
                actions: [
                    Action {
                        iconName: "edit"
                        text: T.tr(page.appRoot, "编辑服务器")
                        onTriggered: page.appRoot.showServerEdit(modelData.id)
                    }
                ]
            }

            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: units.gu(1.5)
                anchors.rightMargin: units.gu(1.5)
                radius: units.gu(1)
                color: "#151f27"
                border.width: units.dp(1)
                border.color: "#233340"

                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.left: parent.left
                    anchors.right: connectBadge.left
                    anchors.leftMargin: units.gu(1.5)
                    anchors.rightMargin: units.gu(1)
                    spacing: units.gu(0.35)

                    Label {
                        width: parent.width
                        elide: Text.ElideRight
                        text: modelData.name && modelData.name.length ? modelData.name : modelData.host
                        color: "#edf2f5"
                        font.bold: true
                        font.pixelSize: FontUtils.sizeToPixels("medium")
                    }
                    Label {
                        width: parent.width
                        elide: Text.ElideRight
                        text: modelData.host + ":" + modelData.port + " · " + modelData.username
                        color: "#8ba0ae"
                        font.pixelSize: FontUtils.sizeToPixels("small")
                    }
                }

                Rectangle {
                    id: connectBadge
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.right: parent.right
                    anchors.rightMargin: units.gu(1.5)
                    width: connectLbl.implicitWidth + units.gu(2)
                    height: units.gu(3.4)
                    radius: units.gu(0.6)
                    color: "#16303b"
                    border.width: units.dp(1)
                    border.color: "#2a5666"

                    Label {
                        id: connectLbl
                        anchors.centerIn: parent
                        text: T.tr(page.appRoot, "连接")
                        color: "#4cd3e8"
                        font.pixelSize: FontUtils.sizeToPixels("small")
                    }
                }
            }

            MouseArea {
                anchors.fill: parent
                onClicked: page.appRoot.connectServer(modelData.id)
            }
        }
    }

    Label {
        id: swipeHint
        anchors.bottom: parent.bottom
        anchors.bottomMargin: units.gu(1.5)
        anchors.horizontalCenter: parent.horizontalCenter
        visible: page.appRoot && page.appRoot.servers.length > 0
        color: "#5e7686"
        font.pixelSize: FontUtils.sizeToPixels("x-small")
        text: T.tr(page.appRoot, "左滑编辑 · 右滑删除")
    }
}
