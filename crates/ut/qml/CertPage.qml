import QtQuick 2.4
import Ubuntu.Components 1.3
import "api.js" as Api
import "Translation.js" as T

Page {
    id: page
    objectName: "certPage"
    property var appRoot

    header: PageHeader {
        id: header
        title: T.tr(page.appRoot, "服务器证书")
    }

    function formatFingerprint(hex) {
        if (!hex) return ""
        var out = []
        var upper = hex.toUpperCase()
        for (var i = 0; i < upper.length; i += 2) {
            out.push(upper.substr(i, 2))
        }
        return out.join(":")
    }

    Rectangle { anchors.fill: parent; color: "#0d1318" }

    Column {
        anchors.top: parent.top
        anchors.topMargin: header.height + units.gu(2.5)
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: units.gu(2)
        anchors.rightMargin: units.gu(2)
        spacing: units.gu(2)

        Label {
            width: parent.width
            wrapMode: Text.WordWrap
            color: "#dce6ec"
            font.pixelSize: FontUtils.sizeToPixels("small")
            text: T.tr(page.appRoot, "此服务器使用尚未信任的证书。请核对以下 SHA-256 指纹后决定是否继续：")
        }

        Rectangle {
            width: parent.width
            height: fpLabel.implicitHeight + units.gu(2.4)
            radius: units.gu(1)
            color: "#151f27"
            border.width: units.dp(1)
            border.color: "#233340"

            Label {
                id: fpLabel
                objectName: "certFingerprint"
                anchors.fill: parent
                anchors.margins: units.gu(1.2)
                wrapMode: Text.WrapAnywhere
                color: "#4cd3e8"
                font.family: "monospace"
                font.pixelSize: FontUtils.sizeToPixels("small")
                text: page.appRoot && page.appRoot.pendingCert
                      ? page.formatFingerprint(page.appRoot.pendingCert.sha256 || "")
                      : ""
            }
        }

        Rectangle {
            objectName: "trustCertButton"
            width: parent.width
            height: units.gu(5.5)
            radius: units.gu(0.9)
            color: "#22b8cf"
            Label {
                anchors.centerIn: parent
                text: T.tr(page.appRoot, "信任并连接")
                color: "#0b1419"
                font.bold: true
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    Api.post("/trust-cert", {}, function (status) {
                        page.appRoot.refreshState(function () {
                            if (status === 200) page.appRoot.showChannels()
                        })
                    })
                }
            }
        }

        Rectangle {
            objectName: "rejectCertButton"
            width: parent.width
            height: units.gu(5.5)
            radius: units.gu(0.9)
            color: "#1c2a35"
            border.width: units.dp(1)
            border.color: "#2b3e4d"
            Label {
                anchors.centerIn: parent
                text: T.tr(page.appRoot, "拒绝")
                color: "#edf2f5"
            }
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    Api.post("/disconnect", {}, function () {
                        page.appRoot.goHome()
                    })
                }
            }
        }
    }
}
