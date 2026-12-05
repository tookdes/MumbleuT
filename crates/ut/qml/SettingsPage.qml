import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "settingsPage"
    property var appRoot

    readonly property string currentMode: (page.appRoot && page.appRoot.appSettings && page.appRoot.appSettings.pttMode)
            ? page.appRoot.appSettings.pttMode
            : "ptt"
    readonly property string currentLang: (page.appRoot && page.appRoot.appSettings && page.appRoot.appSettings.language)
            ? page.appRoot.appSettings.language
            : "zh"

    header: PageHeader {
        id: header
        title: T.tr(page.appRoot, "设置")
    }

    function patch(values) {
        Api.patch("/settings", values, function () {
            page.appRoot.refreshState()
        })
    }

    Rectangle { anchors.fill: parent; color: "#0d1318" }

    Flickable {
        anchors.fill: parent
        anchors.topMargin: header.height
        contentHeight: col.height + units.gu(4)
        clip: true

        Column {
            id: col
            width: parent.width - units.gu(3)
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: units.gu(1.5)

            Item { width: 1; height: units.gu(1) }

            // ---- Transmit mode ----
            Label {
                text: T.tr(page.appRoot, "说话方式")
                color: "#8ba0ae"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }

            Column {
                width: parent.width
                spacing: units.gu(1)

                // Option 1: Push to talk
                Rectangle {
                    objectName: "modePtt"
                    width: parent.width
                    height: pttCol.implicitHeight + units.gu(2.4)
                    radius: units.gu(1)
                    color: page.currentMode === "ptt" ? "#152b34" : "#151f27"
                    border.width: units.dp(1.5)
                    border.color: page.currentMode === "ptt" ? "#22b8cf" : "#233340"

                    Row {
                        anchors.fill: parent
                        anchors.margins: units.gu(1.2)
                        spacing: units.gu(1.2)

                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: units.gu(2)
                            height: units.gu(2)
                            radius: width / 2
                            color: "transparent"
                            border.width: units.dp(2)
                            border.color: page.currentMode === "ptt" ? "#22b8cf" : "#5e7686"
                            Rectangle {
                                anchors.centerIn: parent
                                width: units.gu(1)
                                height: units.gu(1)
                                radius: width / 2
                                visible: page.currentMode === "ptt"
                                color: "#22b8cf"
                            }
                        }

                        Column {
                            id: pttCol
                            width: parent.width - units.gu(3.5)
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: units.gu(0.3)
                            Label {
                                width: parent.width
                                text: T.tr(page.appRoot, "按键说话")
                                color: "#edf2f5"
                                font.bold: true
                                font.pixelSize: FontUtils.sizeToPixels("medium")
                            }
                            Label {
                                width: parent.width
                                wrapMode: Text.WordWrap
                                text: T.tr(page.appRoot, "按住底部按钮开麦发送，松开后关闭麦克风。")
                                color: "#8ba0ae"
                                font.pixelSize: FontUtils.sizeToPixels("small")
                            }
                        }
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ pttMode: "ptt" }) }
                }

                // Option 2: Voice activity
                Rectangle {
                    objectName: "modeVad"
                    width: parent.width
                    height: vadCol.implicitHeight + units.gu(2.4)
                    radius: units.gu(1)
                    color: page.currentMode === "vad" ? "#152b34" : "#151f27"
                    border.width: units.dp(1.5)
                    border.color: page.currentMode === "vad" ? "#22b8cf" : "#233340"

                    Row {
                        anchors.fill: parent
                        anchors.margins: units.gu(1.2)
                        spacing: units.gu(1.2)

                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: units.gu(2)
                            height: units.gu(2)
                            radius: width / 2
                            color: "transparent"
                            border.width: units.dp(2)
                            border.color: page.currentMode === "vad" ? "#22b8cf" : "#5e7686"
                            Rectangle {
                                anchors.centerIn: parent
                                width: units.gu(1)
                                height: units.gu(1)
                                radius: width / 2
                                visible: page.currentMode === "vad"
                                color: "#22b8cf"
                            }
                        }

                        Column {
                            id: vadCol
                            width: parent.width - units.gu(3.5)
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: units.gu(0.3)
                            Label {
                                width: parent.width
                                text: T.tr(page.appRoot, "语音激活")
                                color: "#edf2f5"
                                font.bold: true
                                font.pixelSize: FontUtils.sizeToPixels("medium")
                            }
                            Label {
                                width: parent.width
                                wrapMode: Text.WordWrap
                                text: T.tr(page.appRoot, "麦克风保持监听，仅检测到人声时自动发送。")
                                color: "#8ba0ae"
                                font.pixelSize: FontUtils.sizeToPixels("small")
                            }
                        }
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ pttMode: "vad" }) }
                }

                // Option 3: Continuous transmission
                Rectangle {
                    objectName: "modeContinuous"
                    width: parent.width
                    height: contCol.implicitHeight + units.gu(2.4)
                    radius: units.gu(1)
                    color: page.currentMode === "continuous" ? "#122b24" : "#151f27"
                    border.width: units.dp(1.5)
                    border.color: page.currentMode === "continuous" ? "#2bbf8a" : "#233340"

                    Row {
                        anchors.fill: parent
                        anchors.margins: units.gu(1.2)
                        spacing: units.gu(1.2)

                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: units.gu(2)
                            height: units.gu(2)
                            radius: width / 2
                            color: "transparent"
                            border.width: units.dp(2)
                            border.color: page.currentMode === "continuous" ? "#2bbf8a" : "#5e7686"
                            Rectangle {
                                anchors.centerIn: parent
                                width: units.gu(1)
                                height: units.gu(1)
                                radius: width / 2
                                visible: page.currentMode === "continuous"
                                color: "#2bbf8a"
                            }
                        }

                        Column {
                            id: contCol
                            width: parent.width - units.gu(3.5)
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: units.gu(0.3)
                            Label {
                                width: parent.width
                                text: T.tr(page.appRoot, "持续发送")
                                color: "#edf2f5"
                                font.bold: true
                                font.pixelSize: FontUtils.sizeToPixels("medium")
                            }
                            Label {
                                width: parent.width
                                wrapMode: Text.WordWrap
                                text: T.tr(page.appRoot, "开麦后持续发送音频流，不做音量门限截断。")
                                color: "#8ba0ae"
                                font.pixelSize: FontUtils.sizeToPixels("small")
                            }
                        }
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ pttMode: "continuous" }) }
                }
            }

            // ---- Language ----
            Item { width: 1; height: units.gu(0.5) }
            Label {
                text: T.tr(page.appRoot, "语言")
                color: "#8ba0ae"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }

            Row {
                width: parent.width
                spacing: units.gu(1)

                Rectangle {
                    objectName: "langZh"
                    width: (parent.width - units.gu(1)) / 2
                    height: units.gu(5)
                    radius: units.gu(0.8)
                    color: page.currentLang === "zh" ? "#152b34" : "#151f27"
                    border.width: units.dp(1.5)
                    border.color: page.currentLang === "zh" ? "#22b8cf" : "#233340"
                    Label {
                        anchors.centerIn: parent
                        text: T.tr(page.appRoot, "中文")
                        color: page.currentLang === "zh" ? "#edf2f5" : "#8ba0ae"
                        font.bold: page.currentLang === "zh"
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ language: "zh" }) }
                }

                Rectangle {
                    objectName: "langEn"
                    width: (parent.width - units.gu(1)) / 2
                    height: units.gu(5)
                    radius: units.gu(0.8)
                    color: page.currentLang === "en" ? "#152b34" : "#151f27"
                    border.width: units.dp(1.5)
                    border.color: page.currentLang === "en" ? "#22b8cf" : "#233340"
                    Label {
                        anchors.centerIn: parent
                        text: "English"
                        color: page.currentLang === "en" ? "#edf2f5" : "#8ba0ae"
                        font.bold: page.currentLang === "en"
                    }
                    MouseArea { anchors.fill: parent; onClicked: page.patch({ language: "en" }) }
                }
            }

            // ---- Client certificate ----
            Item { width: 1; height: units.gu(0.5) }
            Label {
                text: T.tr(page.appRoot, "客户端证书")
                color: "#8ba0ae"
                font.pixelSize: FontUtils.sizeToPixels("small")
            }
            Rectangle {
                width: parent.width
                height: certHintLabel.implicitHeight + units.gu(2.4)
                radius: units.gu(1)
                color: "#151f27"
                border.width: units.dp(1)
                border.color: "#233340"

                Label {
                    id: certHintLabel
                    objectName: "clientCertHint"
                    anchors.fill: parent
                    anchors.margins: units.gu(1.2)
                    wrapMode: Text.WordWrap
                    color: "#c5d4de"
                    font.pixelSize: FontUtils.sizeToPixels("small")
                    text: T.tr(page.appRoot, "已生成本地身份证书，用于向 Murmur 服务器注册身份。")
                }
            }
        }
    }
}
