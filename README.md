# MumbleuT

Ubuntu Touch 上的 Mumble 语音客户端。面向 Nexus 5 / Ubuntu Touch 16.04（armhf），对接官方 Murmur / mumble-server 1.3–1.5。

当前版本：**0.1.8**

## 功能

- 服务器书签：主机、端口（默认 64738）、用户名、密码、访问令牌
- 首次连接的服务器证书指纹确认（TOFU），信任后写入书签
- 频道树与用户列表、说话指示、点击进频道
- 两种说话方式，麦克风行为不同：
  - 按键说话（PTT）：只有按住底部说话键时才开麦克风
  - 语音激活（VAD）：麦克风常开，检测到说话自动发送
- 底部voice条会显示当前状态（按住说话 / 语音激活·麦克风常开 / 正在说话… / 麦克风已关闭）
- 闭麦 / 闭听，文本聊天
- UDP 语音，UDP 不通时自动回退 TCP `UDPTunnel`
- 本地 `--mock-server` 演示模式，用于无网界面走查与无头冒烟

## 架构

```
┌─────────────────────────────┐
│ qmlscene  (QML / UITK 1.3)  │  ← 桌面图标启动，Ubuntu Touch 的前台进程
│   Main / Home / Channel /   │
│   Chat / Settings / Cert    │
└──────────────┬──────────────┘
               │ HTTP JSON，仅回环 127.0.0.1:48400–48415
┌──────────────┴──────────────┐
│ mumbleut  (Rust，--no-ui 子进程)
│   client  会话 / 书签 / 证书状态
│   protocol TLS 控制 + UDP 语音
│   crypt   OCB2-AES128（CryptState）
│   proto   protobuf / UDP 帧编解码
│   audio   PulseAudio + libopus
└───────┬───────────────┬─────┘
        │ TLS/TCP/UDP    │ PulseAudio
        ▼                ▼
     Murmur          麦克风 / 扬声器
```

`bin/mumbleut` 用 `exec` 变成 `qmlscene`，让 Ubuntu Touch 的启动动画跟随同一个 PID；Rust 后端作为 `--no-ui` 子进程运行，通过 `PR_SET_PDEATHSIG` 跟随 UI 生命周期。UI 与后端之间是纯 JSON HTTP，语音数据不经过 HTTP。

### 音频管线

- 采集：PulseAudio 以 48 kHz 立体声录制，左右混成单声道后用 Opus 编码为 20 ms 帧。
- 播放：每个说话者一个抖动队列，按固定 20 ms 节拍取帧解码、混音后写入 Pulse；空闲时补静音，避免声卡欠载。
- 预缓冲 120 ms（6 帧）吸收网络抖动；某帧丢失时用 Opus 丢包隐藏（PLC）补帧，连续丢包超过 1 秒才判定说话结束。
- Ubuntu Touch 会把新播放流恢复成静音，应用会主动把自己那条流（`MumbleuT voice out`）解静音并设为满音量，使用 `media.role=phone` 走外放。

### 协议实现

- 控制通道：TLS（rustls + ring），帧格式 `[u16 type][u32 length][protobuf]`。
- 语音加密：OCB2-AES128，按官方 `CryptStateOCB2` 逐位兼容移植，含 4 字节 UDP 头与滑动 nonce 窗口。
- 语音格式：优先 Mumble 1.5 的 protobuf UDP（`Audio` / `Ping`），同时兼容 1.3/1.4 的旧格式；UDP 探测失败时通过 `UDPTunnel` 走 TCP。
- TOFU：首次连接展示服务器证书 SHA-256 指纹，确认后写入书签，之后按指纹校验。

不移植官方 Qt 6 桌面客户端（依赖体积与本机 Qt 5.12 / glibc 2.23 不兼容），只按其协议与加密实现重写。

## 目录结构

```
crates/
  proto/      手写 protobuf 子集、TCP 帧、UDP 语音/发 ping 编解码
  crypt/      Mumble CryptState（OCB2-AES128）
  protocol/   TLS 连接、会话状态机、UDP/TCP 隧道、TOFU 校验
  audio/      PulseAudio simple + libopus，抖动缓冲、PLC、自动解静音
  client/     书签/设置持久化、频道树、会话状态、mock 服务器
  ut/         localhost JSON API + qmlscene 启动器
    qml/      UITK 前端
ut/           click 打包：manifest、desktop、apparmor、build/install/verify 脚本
docs/         移植与构建笔记
```

## 构建

工具链全部放在设备 `$HOME/Env`（userdata），不写入只读 rootfs。见 `~/AGENTS.md` 与 `docs/ubuntu-touch.md`。

```sh
. ~/Env/env.sh          # rustc/cargo + gcc sysroot
ut/build.sh             # 跑单测 + 组装 + click build
ut/install.sh           # pkcon 安装（用户范围）
```

产物：`ut/dist/com.tooktang.mumbleut_<version>_armhf.click`。

构建依赖系统已带的 `libopus0`、`libpulse0`；`crates/audio/build.rs` 会在 `OUT_DIR` 建好无版本号的 `.so` 软链以便链接。

### 无头冒烟

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software MUMBLEUT_DUMP_TREE=1 \
  ./target/release/mumbleut --mock-server --smoke-test 8
```

会依次走查首页 → 设置 → 频道 → 聊天 → 证书 → 编辑页，并在日志输出 `[ui] ready` 与界面树。

## 使用

1. 打开 Mumble，右上角「+」添加服务器（主机、端口、用户名、可选密码/令牌）。
2. 点书签连接；首次会显示服务器证书指纹，点「信任并连接」。
3. 进入频道后可看到用户与说话高亮；底部按住「按住说话」讲话，松开结束。
4. 设置里可切「语音激活」、切换中英文。

后台保活：Click 应用无法自行加入系统白名单，需要用 **UT Tweak Tool → Apps → Prevent app suspension** 把 `com.tooktang.mumbleut_MumbleuT` 加入，通话时界面也会保持亮屏。

## 已知限制

- 未实现：位置音频、耳语/私聊、ACL/Ban 管理、CELT/Speex、RNNoise、录音、公共服务器目录。
- 实时语音对到服务器的 UDP 丢包/抖动敏感；当前预缓冲 120 ms，网络较差时可继续调大（代价是延迟升高）。
- AppArmor 会拒绝 PulseAudio 共享内存（日志里的 `shm_open Permission denied` 属正常噪音），Pulse 自动改用 socket 传输。

## 许可与致谢

- 本项目采用 BSD-3-Clause，见 `LICENSE`。
- OCB2-AES128 加密（`crates/crypt`）与协议细节移植自 [mumble-voip/mumble](https://github.com/mumble-voip/mumble)（BSD-3-Clause），仅取协议与加密，不含其桌面 UI。
- 协议参考：mumble 仓库 `docs/dev/network-protocol/`、`src/Mumble.proto`、`src/MumbleUDP.proto`、`CryptStateOCB2`。

## 版本记录

| 版本 | 要点 |
| --- | --- |
| 0.1.0 | 首个可用包：书签、证书信任、频道树、PTT、聊天 |
| 0.1.1 | 修复未信任证书被"断开"覆盖、错误信息不显示 |
| 0.1.2 | PulseAudio `pa_sample_spec` 布局修正，48 kHz 立体声 |
| 0.1.3 | 1.5 protobuf UDP 语音收发、UDP ping、日志 |
| 0.1.4–0.1.5 | 应用主动解静音自己的播放流 |
| 0.1.6 | 及时收发 UDP、播放固定 20 ms 节拍 + 抖动缓冲 |
| 0.1.7 | 60 ms 预缓冲 |
| 0.1.8 | 120 ms 预缓冲、500 ms 队列上限、Opus 丢包隐藏（PLC） |
