.pragma library

var EN = {
    "Mumble": "Mumble",
    "服务器": "Servers",
    "添加服务器": "Add server",
    "编辑服务器": "Edit server",
    "名称": "Name",
    "主机": "Host",
    "端口": "Port",
    "用户名": "Username",
    "密码": "Password",
    "访问令牌": "Access tokens",
    "保存": "Save",
    "取消": "Cancel",
    "删除": "Delete",
    "连接": "Connect",
    "断开": "Disconnect",
    "频道": "Channels",
    "聊天": "Chat",
    "设置": "Settings",
    "当前": "Here",
    "我": "You",
    "按键说话": "Push to talk",
    "语音激活": "Voice activity",
    "持续发送": "Continuous",
    "按住说话": "Hold to talk",
    "松开停止": "Release to stop",
    "正在发送…": "Transmitting…",
    "等待说话": "Listening",
    "持续发送中": "Live mic",
    "点击闭麦": "Tap to mute",
    "点击开麦": "Tap to unmute",
    "闭麦": "Mute",
    "已闭麦": "Muted",
    "闭听": "Deafen",
    "已闭听": "Deafened",
    "未连接": "Disconnected",
    "连接中…": "Connecting…",
    "已连接": "Connected",
    "等待确认证书": "Verify certificate",
    "服务器证书": "Server certificate",
    "此服务器使用尚未信任的证书。请核对以下 SHA-256 指纹后决定是否继续：": "This server presented an untrusted certificate. Verify its SHA-256 fingerprint before continuing:",
    "信任并连接": "Trust and connect",
    "拒绝": "Reject",
    "语言": "Language",
    "中文": "中文",
    "English": "English",
    "说话方式": "Transmit mode",
    "按键说话：按住底部按钮开麦发送，松开后关闭麦克风。": "Push to talk: mic opens and transmits only while holding the talk button.",
    "语音激活：麦克风保持监听，仅检测到人声时自动发送。": "Voice activity: mic monitors input and transmits only when speech is detected.",
    "持续发送：开麦后持续发送音频流，不做音量门限截断。": "Continuous: transmits audio continuously while unmuted, without a voice gate.",
    "按住底部按钮开麦发送，松开后关闭麦克风。": "Mic opens and transmits only while holding the talk button.",
    "麦克风保持监听，仅检测到人声时自动发送。": "Monitors input and transmits only when speech is detected.",
    "开麦后持续发送音频流，不做音量门限截断。": "Transmits continuously while unmuted, without a voice gate.",
    "客户端证书": "Client certificate",
    "已生成本地身份证书，用于向 Murmur 服务器注册身份。": "A local identity certificate has been generated for registering with Murmur servers.",
    "暂无服务器": "No servers yet",
    "点右上角 + 添加一台 Murmur 服务器。": "Tap + in the top right to add a Murmur server.",
    "左滑编辑 · 右滑删除": "Swipe left to edit · right to delete",
    "发送": "Send",
    "输入消息…": "Message…",
    "暂无聊天记录": "No messages yet",
    "UDP": "UDP",
    "TCP 隧道": "TCP tunnel",
    "启动超时：无法连接本地服务": "Startup timed out: local service unreachable",
    "主机不能为空": "Host is required",
    "例如 voice.example.net": "e.g. voice.example.net",
    "逗号分隔（可选）": "Comma separated (optional)",
    "可选": "Optional"
}

function tr(appRoot, text) {
    var lang = "zh"
    if (appRoot && appRoot.appSettings && appRoot.appSettings.language) {
        lang = appRoot.appSettings.language
    }
    if (appRoot && appRoot.localeRevision !== undefined) {
        var _rev = appRoot.localeRevision
        _rev = _rev
    }
    if (lang === "en" && EN[text]) return EN[text]
    return text
}
