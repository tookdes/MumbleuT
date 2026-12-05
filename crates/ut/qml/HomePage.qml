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
        color: "#0b151a"
    }

    Label {
        anchors.centerIn: parent
        width: parent.width - units.gu(6)
        wrapMode: Text.WordWrap
        horizontalAlignment: Text.AlignHCenter
        visible: page.appRoot && page.appRoot.servers.length === 0
        color: "#7f93a0"
        text: T.tr(page.appRoot, "暂无服务器") + "\n" + T.tr(page.appRoot, "点右上角添加一台 Murmur / mumble-server。")
        objectName: "emptyServersLabel"
    }

    ListView {
        id: list
        objectName: "serverList"
        anchors.fill: parent
        anchors.topMargin: header.height
        model: page.appRoot ? page.appRoot.servers : []
        clip: true
        delegate: ListItem {
            height: units.gu(8)
            color: "#0b151a"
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
            ListItemLayout {
                title.text: modelData.name && modelData.name.length ? modelData.name : modelData.host
                title.color: "#f2f7f8"
                subtitle.text: modelData.host + ":" + modelData.port + " · " + modelData.username
                subtitle.color: "#7f93a0"
            }
            MouseArea {
                anchors.fill: parent
                onClicked: page.appRoot.connectServer(modelData.id)
            }
        }
    }
}
