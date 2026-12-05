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

    Column {
        anchors.fill: parent
        anchors.topMargin: header.height + units.gu(2)
        anchors.leftMargin: units.gu(2)
        anchors.rightMargin: units.gu(2)
        spacing: units.gu(2)

        Label {
            width: parent.width
            wrapMode: Text.WordWrap
            color: "#f2f7f8"
            text: T.tr(page.appRoot, "此服务器使用尚未信任的证书。指纹：")
        }
        Label {
            objectName: "certFingerprint"
            width: parent.width
            wrapMode: Text.WrapAnywhere
            color: "#1EB3CD"
            font.pixelSize: FontUtils.sizeToPixels("small")
            text: page.appRoot && page.appRoot.pendingCert
                  ? (page.appRoot.pendingCert.sha256 || "")
                  : ""
        }
        Rectangle {
            objectName: "trustCertButton"
            width: parent.width
            height: units.gu(5)
            radius: units.gu(0.6)
            color: "#1EB3CD"
            Label {
                anchors.centerIn: parent
                text: T.tr(page.appRoot, "信任并连接")
                color: "#0b151a"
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
            height: units.gu(5)
            radius: units.gu(0.6)
            color: "#1c2a33"
            Label {
                anchors.centerIn: parent
                text: T.tr(page.appRoot, "拒绝")
                color: "#f2f7f8"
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
