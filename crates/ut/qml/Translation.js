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
    "按住说话": "Hold to talk",
    "静音": "Mute",
    "闭麦": "Mute",
    "闭听": "Deafen",
    "正在说话": "Talking",
    "未连接": "Disconnected",
    "连接中…": "Connecting…",
    "已连接": "Connected",
    "等待确认证书": "Certificate pending",
    "服务器证书": "Server certificate",
    "此服务器使用尚未信任的证书。指纹：": "This server uses an untrusted certificate. Fingerprint:",
    "信任并连接": "Trust and connect",
    "拒绝": "Reject",
    "语言": "Language",
    "中文": "Chinese",
    "English": "English",
    "说话方式": "Talk mode",
    "按键说话": "Push to talk",
    "语音激活": "Voice activity",
    "输入音量": "Input volume",
    "输出音量": "Output volume",
    "客户端证书": "Client certificate",
    "已生成本地身份证书，用于向 Murmur 注册。": "A local identity certificate was generated for Murmur registration.",
    "暂无服务器": "No servers yet",
    "点右上角添加一台 Murmur / mumble-server。": "Tap the plus button to add a Murmur server.",
    "发送": "Send",
    "输入消息…": "Message…",
    "欢迎": "Welcome",
    "UDP 直连": "UDP ready",
    "TCP 隧道": "TCP tunnel",
    "麦开": "mic on",
    "麦关": "mic off",
    "喇叭开": "speaker on",
    "喇叭关": "speaker off",
    "麦克风常开": "Mic always on",
    "麦克风已关闭": "Mic off",
    "正在说话…": "Talking…",
    "正在说话": "Talking",
    "开麦": "Unmute",
    "开听": "Undeafen",
    "语音激活 · 麦克风常开": "Voice activity · mic always on",
    "语音激活：麦克风常开，检测到说话自动发送。": "Voice activity: mic stays on and sends automatically when you speak.",
    "按键说话：只有按住说话键时才开麦。": "Push to talk: mic opens only while holding the talk key.",
    "启动超时：无法连接本地服务": "Startup timed out: local service unreachable",
    "主机不能为空": "Host is required",
    "例如 voice.example.net": "e.g. voice.example.net",
    "逗号分隔": "comma separated",
    "根频道": "Root",
    "自己": "You"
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
