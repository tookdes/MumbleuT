import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

MainView {
    id: root
    objectName: "mumbleRoot"
    applicationName: "com.tooktang.mumbleut"
    anchorToKeyboard: true
    width: units.gu(50)
    height: units.gu(90)
    backgroundColor: "#0d1318"

    property var servers: []
    property var channels: []
    property var chat: []
    property var appSettings: ({ language: "zh", pttMode: "ptt", inputVolume: 100, outputVolume: 100 })
    property var pendingCert: null
    property string status: "disconnected"
    property string errorMessage: ""
    property string welcome: ""
    property string serverName: ""
    property int session: 0
    property int currentChannel: 0
    property bool selfMute: false
    property bool selfDeaf: false
    property bool ptt: false
    property bool audioCapture: false
    property bool audioPlayback: false
    property bool micOpen: false
    property bool selfTalking: false
    property string pttMode: "ptt"
    property string audioError: ""
    property var udpOk: null
    property bool mock: false
    property string bootError: ""
    property bool booted: false
    property bool dumpFetched: false
    property bool dumpEnabled: false
    property bool dumped: false
    property int localeRevision: 0
    property int stateRequestSerial: 0

    Loader {
        id: screenKeep
        active: Qt.platform.pluginName !== "offscreen" && Qt.platform.pluginName !== "minimal"
        source: "ScreenKeep.qml"
        onLoaded: {
            if (item) item.keepOn = root.status === "connected"
        }
    }
    onStatusChanged: {
        if (screenKeep.item) screenKeep.item.keepOn = root.status === "connected"
    }

    Component.onCompleted: {
        Api.root = root
        Api.configureFromArguments(Qt.application.arguments, function (ok) {
            if (!ok) root.bootError = "无法读取本地接口凭据"
        })
    }

    Rectangle {
        anchors.fill: parent
        z: -1
        color: "#0d1318"
    }

    function refreshState(cb) {
        var token = ++root.stateRequestSerial
        Api.get("/state", function (status, data) {
            if (token !== root.stateRequestSerial) return
            if (status === 200 && data) {
                root.status = data.status || "disconnected"
                root.errorMessage = data.error || ""
                root.welcome = data.welcome || ""
                root.serverName = data.serverName || ""
                root.session = data.session || 0
                root.currentChannel = data.currentChannel || 0
                root.selfMute = !!data.selfMute
                root.selfDeaf = !!data.selfDeaf
                root.ptt = !!data.ptt
                root.audioCapture = !!data.audioCapture
                root.audioPlayback = !!data.audioPlayback
                root.micOpen = !!data.micOpen
                root.selfTalking = !!data.selfTalking
                root.audioError = data.audioError || ""
                root.udpOk = data.udpOk
                root.mock = !!data.mock
                root.pendingCert = data.pendingCert || null
                root.channels = data.channels || []
                root.chat = data.chat || []
                if (data.settings) {
                    var oldLanguage = root.appSettings ? root.appSettings.language : ""
                    root.appSettings = data.settings
                    if (oldLanguage !== root.appSettings.language) root.localeRevision++
                }
                root.pttMode = data.pttMode
                        || (data.settings && data.settings.pttMode)
                        || (root.appSettings && root.appSettings.pttMode)
                        || "ptt"
                if (data.seq > Api.seq) Api.seq = data.seq
                if (!root.dumpFetched) {
                    root.dumpFetched = true
                    root.dumpEnabled = !!data.dumpTree
                }
            }
            if (cb) cb(status === 200 && !!data)
        })
    }

    function loadServers(cb) {
        Api.get("/servers", function (status, data) {
            if (status === 200 && data) {
                root.servers = data.servers || []
            }
            if (cb) cb(status === 200)
        })
    }

    property string currentPage: "home"

    function connectServer(id) {
        Api.post("/connect", { id: id }, function (status, data) {
            if (status !== 200) {
                root.errorMessage = (data && data.error && data.error.message)
                        ? data.error.message : "connect failed"
                root.showChannels()
                return
            }
            root.refreshState(function () {
                root.routeForStatus()
            })
        })
    }

    function routeForStatus() {
        if (root.status === "untrusted") {
            root.showCert()
        } else if (root.status === "connected" || root.status === "connecting") {
            if (root.currentPage !== "channels" && root.currentPage !== "chat"
                    && root.currentPage !== "cert" && root.currentPage !== "settings") {
                root.showChannels()
            }
        }
    }

    PageStack { id: pageStack; anchors.fill: parent }

    Item {
        objectName: "bootOverlay"
        anchors.fill: parent
        visible: !root.booted
        z: 10
        ActivityIndicator {
            anchors.centerIn: parent
            running: visible && root.bootError.length === 0
        }
        Label {
            anchors.centerIn: parent
            width: parent.width - units.gu(4)
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            visible: root.bootError.length > 0
            text: root.bootError
            color: "#edf2f5"
        }
    }

    Component { id: homePageComp; HomePage { appRoot: root } }
    Component { id: editPageComp; ServerEditPage { appRoot: root } }
    Component { id: certPageComp; CertPage { appRoot: root } }
    Component { id: channelPageComp; ChannelPage { appRoot: root } }
    Component { id: chatPageComp; ChatPage { appRoot: root } }
    Component { id: settingsPageComp; SettingsPage { appRoot: root } }

    function goHome() {
        root.currentPage = "home"
        pageStack.clear()
        pageStack.push(homePageComp)
    }
    function showServerEdit(id) {
        root.currentPage = "edit"
        pageStack.push(editPageComp, { serverId: id || "" })
    }
    function showSettings() {
        root.currentPage = "settings"
        pageStack.push(settingsPageComp)
    }
    function showCert() {
        if (root.currentPage === "cert") return
        root.currentPage = "cert"
        pageStack.clear()
        pageStack.push(certPageComp)
    }
    function showChannels() {
        if (root.currentPage === "channels") return
        root.currentPage = "channels"
        pageStack.clear()
        pageStack.push(channelPageComp)
    }
    function showChat() {
        root.currentPage = "chat"
        pageStack.push(chatPageComp)
    }

    Timer {
        id: bootTimer
        interval: 300
        running: true
        repeat: true
        triggeredOnStart: true
        property int attempts: 0
        onTriggered: {
            attempts++
            if (attempts > 50 && !root.booted && root.bootError.length === 0) {
                root.bootError = T.tr(root, "启动超时：无法连接本地服务")
            }
            Api.probeOnce(function (ok) {
                if (!ok) return
                root.refreshState(function (stateOk) {
                    if (!root.booted && stateOk) {
                        root.booted = true
                        root.bootError = ""
                        bootTimer.stop()
                        root.loadServers()
                        if (root.status === "connected") root.showChannels()
                        else if (root.status === "untrusted") root.showCert()
                        else root.goHome()
                        Api.post("/ui/ready", {}, function () {})
                        pollTimer.restart()
                        dumpTimer.restart()
                        smokeTimer.restart()
                    }
                })
            })
        }
    }

    Timer {
        id: pollTimer
        interval: 800
        repeat: true
        running: false
        onTriggered: {
            root.refreshState(function () {
                if (root.status === "untrusted") root.showCert()
            })
        }
    }

    Timer {
        id: dumpTimer
        interval: 1000
        repeat: true
        running: true
        onTriggered: {
            if (root.dumped) return
            if (!root.booted || !root.dumpEnabled) return
            root.dumped = true
            Api.dumpTree(root)
            Api.post("/ui/dump", { lines: ["DUMP_COMPLETE"] }, function () {})
        }
    }

    // Headless smoke walks every page so Loader-only binding errors surface.
    Timer {
        id: smokeTimer
        interval: 1400
        repeat: false
        running: false
        onTriggered: {
            if (!root.dumpEnabled) return
            console.log("[smoke-walk] settings")
            pageStack.push(settingsPageComp)
            walkTimer.restart()
        }
    }
    Timer {
        id: walkTimer
        interval: 500
        repeat: true
        running: false
        property int step: 0
        onTriggered: {
            step++
            // Push only: popping a page that owns TextInput SIGSEGVs the
            // offscreen OSK handler. Real navigation still uses clear().
            if (step === 1) {
                console.log("[smoke-walk] chat")
                pageStack.push(chatPageComp)
            } else if (step === 2) {
                console.log("[smoke-walk] cert")
                pageStack.push(certPageComp)
            } else if (step === 3) {
                console.log("[smoke-walk] edit")
                pageStack.push(editPageComp)
            } else if (step === 4) {
                // Channel last so the dump captures the bottom voice bar.
                console.log("[smoke-walk] channels")
                pageStack.push(channelPageComp)
            } else {
                stop()
                Api.dumpTree(root)
                Api.post("/ui/dump", { lines: ["WALK_COMPLETE"] }, function () {})
            }
        }
    }
}
