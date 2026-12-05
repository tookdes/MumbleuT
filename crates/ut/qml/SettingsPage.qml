import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "settingsPage"
    property var appRoot

    header: PageHeader {
        id: header
        title: T.tr(page.appRoot, "设置")
    }

    function patch(values) {
        Api.patch("/settings", values, function () {
            page.appRoot.refreshState()
        })
    }

    function chipColor(active) {
        return active ? "#1EB3CD" : "#1c2a33"
    }

    Flickable {
        anchors.fill: parent
        anchors.topMargin: header.height
        contentHeight: col.height + units.gu(4)
        clip: true
        Column {
            id: col
            width: parent.width - units.gu(4)
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: units.gu(1.5)

            Item { width: 1; height: units.gu(2) }

            Label { text: T.tr(page.appRoot, "语言"); color: "#7f93a0" }
            Row {
                spacing: units.gu(1)
                Rectangle {
                    objectName: "langZh"
                    width: units.gu(12)
                    height: units.gu(4)
                    radius: units.gu(0.5)
                    color: page.chipColor(page.appRoot && page.appRoot.appSettings.language === "zh")
                    Label { anchors.centerIn: parent; text: T.tr(page.appRoot, "中文"); color: "#f2f7f8" }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ language: "zh" }) }
                }
                Rectangle {
                    objectName: "langEn"
                    width: units.gu(12)
                    height: units.gu(4)
                    radius: units.gu(0.5)
                    color: page.chipColor(page.appRoot && page.appRoot.appSettings.language === "en")
                    Label { anchors.centerIn: parent; text: "English"; color: "#f2f7f8" }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ language: "en" }) }
                }
            }

            Label { text: T.tr(page.appRoot, "说话方式"); color: "#7f93a0" }
            Row {
                spacing: units.gu(1)
                Rectangle {
                    objectName: "modePtt"
                    width: units.gu(16)
                    height: units.gu(4.5)
                    radius: units.gu(0.5)
                    color: page.chipColor(page.appRoot && page.appRoot.appSettings.pttMode === "ptt")
                    Label {
                        anchors.centerIn: parent
                        width: parent.width - units.gu(1)
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        text: T.tr(page.appRoot, "按键说话")
                        color: "#f2f7f8"
                        font.pixelSize: FontUtils.sizeToPixels("small")
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ pttMode: "ptt" }) }
                }
                Rectangle {
                    objectName: "modeVad"
                    width: units.gu(16)
                    height: units.gu(4.5)
                    radius: units.gu(0.5)
                    color: page.chipColor(page.appRoot && page.appRoot.appSettings.pttMode === "vad")
                    Label {
                        anchors.centerIn: parent
                        width: parent.width - units.gu(1)
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        text: T.tr(page.appRoot, "语音激活")
                        color: "#f2f7f8"
                        font.pixelSize: FontUtils.sizeToPixels("small")
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ pttMode: "vad" }) }
                }
            }
            Label {
                objectName: "modeHint"
                width: parent.width
                wrapMode: Text.WordWrap
                color: "#9fb3be"
                font.pixelSize: FontUtils.sizeToPixels("small")
                text: (page.appRoot && page.appRoot.appSettings.pttMode === "vad")
                        ? T.tr(page.appRoot, "语音激活：麦克风常开，检测到说话自动发送。")
                        : T.tr(page.appRoot, "按键说话：只有按住说话键时才开麦。")
            }

            Label {
                width: parent.width
                wrapMode: Text.WordWrap
                color: "#7f93a0"
                text: T.tr(page.appRoot, "客户端证书")
            }
            Label {
                objectName: "clientCertHint"
                width: parent.width
                wrapMode: Text.WordWrap
                color: "#f2f7f8"
                text: T.tr(page.appRoot, "已生成本地身份证书，用于向 Murmur 注册。")
            }
        }
    }
}
