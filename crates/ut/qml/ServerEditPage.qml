import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "serverEditPage"
    property var appRoot
    property string serverId: ""
    property string errorMessage: ""

    header: PageHeader {
        id: header
        title: page.serverId.length ? T.tr(page.appRoot, "编辑服务器") : T.tr(page.appRoot, "添加服务器")
        trailingActionBar.actions: [
            Action {
                objectName: "saveServerAction"
                text: T.tr(page.appRoot, "保存")
                iconName: "ok"
                onTriggered: page.save()
            }
        ]
    }

    function load() {
        if (!page.appRoot) return
        var servers = page.appRoot.servers || []
        for (var i = 0; i < servers.length; i++) {
            if (servers[i].id === page.serverId) {
                nameField.text = servers[i].name || ""
                hostField.text = servers[i].host || ""
                portField.text = String(servers[i].port || 64738)
                userField.text = servers[i].username || ""
                passField.text = servers[i].password || ""
                tokenField.text = servers[i].tokens || ""
                return
            }
        }
        portField.text = "64738"
        userField.text = "phablet"
    }

    function save() {
        page.errorMessage = ""
        if (hostField.text.trim().length === 0) {
            page.errorMessage = T.tr(page.appRoot, "主机不能为空")
            return
        }
        var body = {
            id: page.serverId,
            name: nameField.text,
            host: hostField.text.trim(),
            port: parseInt(portField.text, 10) || 64738,
            username: userField.text,
            password: passField.text,
            tokens: tokenField.text
        }
        Api.post("/servers", body, function (status, data) {
            if (status === 200) {
                page.appRoot.loadServers(function () {
                    page.appRoot.goHome()
                })
            } else {
                page.errorMessage = (data && data.error && data.error.message) ? data.error.message : "save failed"
            }
        })
    }

    Component.onCompleted: load()

    Rectangle { anchors.fill: parent; color: "#0d1318" }

    Flickable {
        anchors.fill: parent
        anchors.topMargin: header.height
        contentHeight: form.height + units.gu(4)
        clip: true

        Column {
            id: form
            width: parent.width - units.gu(3)
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: units.gu(1.2)

            Item { width: 1; height: units.gu(1.5) }

            Label { text: T.tr(page.appRoot, "名称"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: nameField; objectName: "nameField"; width: parent.width; placeholderText: "Murmur" }

            Label { text: T.tr(page.appRoot, "主机"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: hostField; objectName: "hostField"; width: parent.width; placeholderText: T.tr(page.appRoot, "例如 voice.example.net") }

            Label { text: T.tr(page.appRoot, "端口"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: portField; objectName: "portField"; width: parent.width; placeholderText: "64738" }

            Label { text: T.tr(page.appRoot, "用户名"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: userField; objectName: "userField"; width: parent.width; placeholderText: "phablet" }

            Label { text: T.tr(page.appRoot, "密码"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: passField; objectName: "passField"; width: parent.width; echoPassword: true; placeholderText: T.tr(page.appRoot, "可选") }

            Label { text: T.tr(page.appRoot, "访问令牌"); color: "#8ba0ae"; font.pixelSize: FontUtils.sizeToPixels("small") }
            Field { id: tokenField; objectName: "tokenField"; width: parent.width; placeholderText: T.tr(page.appRoot, "逗号分隔（可选）") }

            Label {
                objectName: "serverEditError"
                visible: page.errorMessage.length > 0
                text: page.errorMessage
                color: "#f5bcbc"
                wrapMode: Text.WordWrap
                width: parent.width
            }
        }
    }
}
