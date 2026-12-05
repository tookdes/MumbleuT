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
        title: T.tr(page.appRoot, "频道")
        subtitle: page.statusText()
        trailingActionBar.actions: [
            Action {
                objectName: "chatAction"
                text: T.tr(page.appRoot, "聊天")
                iconName: "message"
                onTriggered: page.appRoot.showChat()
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

    function statusText() {
        if (!page.appRoot) return ""
        if (page.appRoot.status === "connecting") return T.tr(page.appRoot, "连接中…")
        if (page.appRoot.status === "connected") {
            var extra = page.appRoot.udpOk === false
                    ? T.tr(page.appRoot, "TCP 隧道")
                    : T.tr(page.appRoot, "UDP 直连")
            var mic
            if (page.appRoot.selfMute) {
                mic = T.tr(page.appRoot, "麦关")
            } else if (page.appRoot.pttMode === "vad") {
                mic = page.appRoot.selfTalking
                        ? T.tr(page.appRoot, "正在说话")
                        : T.tr(page.appRoot, "麦克风常开")
            } else {
                mic = page.appRoot.ptt
                        ? T.tr(page.appRoot, "正在说话")
                        : T.tr(page.appRoot, "按住说话")
            }
            var spk = page.appRoot.audioPlayback ? T.tr(page.appRoot, "喇叭开") : T.tr(page.appRoot, "喇叭关")
            return T.tr(page.appRoot, "已连接") + " · " + extra + " · " + mic + " · " + spk
        }
        if (page.appRoot.status === "untrusted") return T.tr(page.appRoot, "等待确认证书")
        if (page.appRoot.errorMessage && page.appRoot.errorMessage.length)
            return T.tr(page.appRoot, "未连接") + " · " + page.appRoot.errorMessage
        return T.tr(page.appRoot, "未连接")
    }

    readonly property var rows: {
        var _channels = page.appRoot ? page.appRoot.channels : []
        return page.buildRows(_channels)
    }

    function treeModel() {
        return page.rows
    }

    function buildRows(channels) {
        channels = channels || []
        var rows = []
        var visited = {}
        function walk(ch, depth) {
            if (!ch || visited[ch.id] || depth > 64) return
            visited[ch.id] = true
            rows.push({
                kind: "channel",
                id: ch.id,
                name: ch.name,
                depth: depth,
                talking: false,
                mute: false
            })
            var users = ch.users || []
            for (var u = 0; u < users.length; u++) {
                rows.push({
                    kind: "user",
                    id: users[u].session,
                    name: users[u].name,
                    depth: depth + 1,
                    talking: !!users[u].talking,
                    mute: !!(users[u].selfMute || users[u].mute)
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
            var isRoot = true
            for (var j = 0; j < channels.length; j++) {
                if (channels[j].id === channels[i].parent && channels[i].id !== channels[i].parent) {
                    isRoot = channels[i].parent === channels[i].id
                }
            }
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

    Rectangle { anchors.fill: parent; color: "#0b151a" }

    Label {
        id: errorBanner
        objectName: "channelError"
        anchors.top: parent.top
        anchors.topMargin: header.height + units.gu(1)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.margins: units.gu(2)
        visible: page.appRoot && page.appRoot.status !== "connected"
                 && page.appRoot.status !== "connecting"
                 && page.appRoot.errorMessage && page.appRoot.errorMessage.length
        wrapMode: Text.WordWrap
        color: "#e07070"
        text: page.appRoot ? (page.appRoot.errorMessage || "") : ""
    }

    ListView {
        id: tree
        objectName: "channelTree"
        anchors.top: errorBanner.visible ? errorBanner.bottom : parent.top
        anchors.topMargin: errorBanner.visible ? units.gu(1) : header.height
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: ptt.top
        model: page.rows
        clip: true
        delegate: ListItem {
            height: units.gu(6)
            color: modelData.talking ? "#16343c" : "#0b151a"
            ListItemLayout {
                title.text: (modelData.kind === "channel" ? "# " : "  ") + modelData.name
                title.color: modelData.talking ? "#1EB3CD" : "#f2f7f8"
                subtitle.text: modelData.kind === "user" && modelData.mute ? T.tr(page.appRoot, "闭麦") : ""
                subtitle.color: "#7f93a0"
                padding.leading: units.gu(1 + modelData.depth * 2)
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

    PttBar {
        id: ptt
        appRoot: page.appRoot
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }
}
