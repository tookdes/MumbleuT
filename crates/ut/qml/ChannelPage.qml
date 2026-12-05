import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "channelPage"
    property var appRoot

    header: PageHeader {
        id: header
        title: (page.appRoot && page.appRoot.serverName && page.appRoot.serverName.length)
                ? page.appRoot.serverName
                : T.tr(page.appRoot, "频道")
        subtitle: page.statusText()
        trailingActionBar.actions: [
            Action {
                objectName: "chatAction"
                text: T.tr(page.appRoot, "聊天")
                iconName: "message"
                onTriggered: page.appRoot.showChat()
            },
            Action {
                objectName: "channelSettingsAction"
                text: T.tr(page.appRoot, "设置")
                iconName: "settings"
                onTriggered: page.appRoot.showSettings()
            },
            Action {
                objectName: "disconnectAction"
                text: T.tr(page.appRoot, "断开")
                iconName: "close"
                onTriggered: {
                    Api.post("/disconnect", {}, function () {
                        page.appRoot.goHome()
                    })
                }
            }
        ]
    }

    function modeLabel() {
        var m = page.appRoot ? page.appRoot.pttMode : "ptt"
        if (m === "vad") return T.tr(page.appRoot, "语音激活")
        if (m === "continuous") return T.tr(page.appRoot, "持续发送")
        return T.tr(page.appRoot, "按键说话")
    }

    function statusText() {
        if (!page.appRoot) return ""
        if (page.appRoot.status === "connecting") return T.tr(page.appRoot, "连接中…")
        if (page.appRoot.status === "connected") {
            var transport = page.appRoot.udpOk === false
                    ? T.tr(page.appRoot, "TCP 隧道")
                    : T.tr(page.appRoot, "UDP")
            return transport + " · " + page.modeLabel()
        }
        if (page.appRoot.status === "untrusted") return T.tr(page.appRoot, "等待确认证书")
        if (page.appRoot.errorMessage && page.appRoot.errorMessage.length)
            return T.tr(page.appRoot, "未连接") + " · " + page.appRoot.errorMessage
        return T.tr(page.appRoot, "未连接")
    }

    readonly property var rows: {
        var _channels = page.appRoot ? page.appRoot.channels : []
        var _cur = page.appRoot ? page.appRoot.currentChannel : -1
        var _sess = page.appRoot ? page.appRoot.session : 0
        return page.buildRows(_channels, _cur, _sess)
    }

    function treeModel() {
        return page.rows
    }

    function buildRows(channels, currentChannel, selfSession) {
        channels = channels || []
        var rows = []
        var visited = {}
        function walk(ch, depth) {
            if (!ch || visited[ch.id] || depth > 64) return
            visited[ch.id] = true
            var users = ch.users || []
            rows.push({
                kind: "channel",
                id: ch.id,
                name: ch.name,
                depth: depth,
                talking: false,
                mute: false,
                deaf: false,
                isCurrent: ch.id === currentChannel,
                isSelf: false,
                userCount: users.length
            })
            for (var u = 0; u < users.length; u++) {
                rows.push({
                    kind: "user",
                    id: users[u].session,
                    name: users[u].name,
                    depth: depth + 1,
                    talking: !!users[u].talking,
                    mute: !!(users[u].selfMute || users[u].mute),
                    deaf: !!(users[u].selfDeaf || users[u].deaf),
                    isCurrent: false,
                    isSelf: users[u].session === selfSession,
                    userCount: 0
                })
            }
            for (var i = 0; i < channels.length; i++) {
                if (channels[i].parent === ch.id && channels[i].id !== ch.id) {
                    walk(channels[i], depth + 1)
                }
            }
        }
        var roots = []
        for (var i = 0; i < channels.length; i++) {
            var parentExists = false
            for (var k = 0; k < channels.length; k++) {
                if (channels[k].id === channels[i].parent && channels[i].id !== channels[i].parent) {
                    parentExists = true
                }
            }
            if (!parentExists || channels[i].id === 0) roots.push(channels[i])
        }
        if (roots.length === 0) roots = channels
        for (var r = 0; r < roots.length; r++) {
            walk(roots[r], 0)
        }
        return rows
    }

    Rectangle { anchors.fill: parent; color: "#0d1318" }

    readonly property string bannerText: {
        if (!page.appRoot) return ""
        if (page.appRoot.status !== "connected" && page.appRoot.status !== "connecting"
                && page.appRoot.errorMessage && page.appRoot.errorMessage.length) {
            return page.appRoot.errorMessage
        }
        if (page.appRoot.status === "connected" && page.appRoot.audioError
                && page.appRoot.audioError.length) {
            return page.appRoot.audioError
        }
        return ""
    }

    Rectangle {
        id: errorBanner
        objectName: "channelError"
        anchors.top: parent.top
        anchors.topMargin: header.height + units.gu(1)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: units.gu(1.5)
        anchors.rightMargin: units.gu(1.5)
        height: visible ? bannerLabel.implicitHeight + units.gu(2) : 0
        radius: units.gu(0.8)
        color: "#331c20"
        border.width: units.dp(1)
        border.color: "#7a3338"
        visible: page.bannerText.length > 0

        Label {
            id: bannerLabel
            anchors.fill: parent
            anchors.margins: units.gu(1)
            wrapMode: Text.WordWrap
            color: "#f5bcbc"
            font.pixelSize: FontUtils.sizeToPixels("small")
            text: page.bannerText
        }
    }

    ListView {
        id: tree
        objectName: "channelTree"
        anchors.top: errorBanner.visible ? errorBanner.bottom : parent.top
        anchors.topMargin: errorBanner.visible ? units.gu(1) : header.height + units.gu(0.5)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: ptt.top
        model: page.rows
        clip: true
        spacing: units.dp(1)

        delegate: Item {
            width: tree.width
            height: modelData.kind === "channel" ? units.gu(5.6) : units.gu(5.2)

            Rectangle {
                anchors.fill: parent
                color: {
                    if (modelData.kind === "channel") {
                        return modelData.isCurrent ? "#152530" : "#111a21"
                    }
                    return modelData.talking ? "#13323c" : "#0d1318"
                }

                Rectangle {
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: units.dp(3)
                    visible: (modelData.kind === "channel" && modelData.isCurrent) || modelData.talking
                    color: "#22b8cf"
                }

                Row {
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.left: parent.left
                    anchors.right: rightTag.left
                    anchors.leftMargin: units.gu(1.5 + modelData.depth * 1.8)
                    anchors.rightMargin: units.gu(1)
                    spacing: units.gu(0.9)

                    // Channel '#' prefix or User status dot
                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: modelData.kind === "channel"
                        text: "#"
                        color: modelData.isCurrent ? "#22b8cf" : "#5e7686"
                        font.bold: true
                        font.pixelSize: FontUtils.sizeToPixels("medium")
                    }

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: modelData.kind === "user"
                        width: units.gu(1)
                        height: units.gu(1)
                        radius: width / 2
                        color: {
                            if (modelData.talking) return "#22b8cf"
                            if (modelData.deaf || modelData.mute) return "#c94a4a"
                            return "#4d6473"
                        }
                    }

                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - units.gu(3)
                        elide: Text.ElideRight
                        text: modelData.name + (modelData.isSelf ? (" (" + T.tr(page.appRoot, "我") + ")") : "")
                        color: {
                            if (modelData.talking) return "#4cd3e8"
                            if (modelData.kind === "channel") return modelData.isCurrent ? "#edf2f5" : "#d0dde5"
                            return (modelData.deaf || modelData.mute) ? "#8ba0ae" : "#edf2f5"
                        }
                        font.bold: modelData.kind === "channel" || modelData.talking
                        font.pixelSize: FontUtils.sizeToPixels(modelData.kind === "channel" ? "medium" : "small")
                    }
                }

                Item {
                    id: rightTag
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.right: parent.right
                    anchors.rightMargin: units.gu(1.5)
                    width: tagText.visible ? tagText.implicitWidth + units.gu(1.4) : 0
                    height: units.gu(2.6)

                    Rectangle {
                        anchors.fill: parent
                        radius: units.gu(0.5)
                        visible: tagText.visible
                        color: {
                            if (modelData.kind === "channel" && modelData.isCurrent) return "#183e4a"
                            if (modelData.deaf || modelData.mute) return "#331c20"
                            return "#1b2833"
                        }
                    }

                    Label {
                        id: tagText
                        anchors.centerIn: parent
                        font.pixelSize: FontUtils.sizeToPixels("x-small")
                        color: {
                            if (modelData.kind === "channel" && modelData.isCurrent) return "#22b8cf"
                            if (modelData.deaf || modelData.mute) return "#f5bcbc"
                            return "#8ba0ae"
                        }
                        visible: text.length > 0
                        text: {
                            if (modelData.kind === "channel") {
                                if (modelData.isCurrent) return T.tr(page.appRoot, "当前")
                                return modelData.userCount > 0 ? String(modelData.userCount) : ""
                            }
                            if (modelData.deaf) return T.tr(page.appRoot, "已闭听")
                            if (modelData.mute) return T.tr(page.appRoot, "已闭麦")
                            return ""
                        }
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    enabled: modelData.kind === "channel"
                    onClicked: {
                        Api.post("/channels/" + modelData.id + "/join", {}, function () {
                            page.appRoot.refreshState()
                        })
                    }
                }
            }
        }
    }

    PttBar {
        id: ptt
        appRoot: page.appRoot
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }
}
