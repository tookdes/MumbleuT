# MumbleuT

Ubuntu Touch（16.04 / armhf）上的原生 Mumble 语音客户端，兼容官方 Murmur / mumble-server 1.3–1.5。

## 主要功能

- **服务器管理**：保存主机、端口（默认 `64738`）、用户名、密码与访问令牌；首次连接展示服务器证书 SHA-256 指纹（TOFU），确认后持久化信任。
- **频道与通话**：展示频道树、当前所在频道、成员说话状态与静音标记，点按频道即可切换；内置频道文本聊天。
- **三种说话方式**：
  - **按键说话（PTT）**：仅在按住底部按钮时打开麦克风并发送音频，松开即停。
  - **语音激活（VAD）**：麦克风保持监听，仅检测到人声时自动发送（含 300 ms 尾音保持，安静时不发包）。
  - **持续发送**：开麦后持续发送音频流，不做音量门限截断；可随时点击底部控制条暂停/恢复发送。
- **独立闭麦 / 闭听**：支持随时闭麦、闭听，通话中也可直接打开设置切换说话方式或中英文界面。
- **可靠语音传输**：优先走 OCB2-AES128 加密 UDP，UDP 持续探活与 NAT 保活，失联 3 秒自动回退 TCP `UDPTunnel`，恢复后自动切回 UDP。
- **离线演示**：支持 `--mock-server` 本地模拟模式，用于界面走查与无头冒烟测试。

## 架构概览

```
┌─────────────────────────────┐
│ qmlscene  (QML / UITK 1.3)  │  ← 桌面图标启动的前台进程
│   Home / Channel / Chat /   │
│   Settings / Cert / Edit    │
└──────────────┬──────────────┘
               │ Localhost JSON HTTP (127.0.0.1:48400–48415)
┌──────────────┴──────────────┐
│ mumbleut  (Rust --no-ui)    │
│   client    会话 / 书签 / 配置
│   protocol  TLS 控制 + UDP/TCP 语音
│   crypt     OCB2-AES128 (CryptState)
│   proto     Mumble protobuf / UDP 帧编解码
│   audio     PulseAudio + libopus
└───────┬───────────────┬─────┘
        │ TLS / UDP      │ PulseAudio
        ▼                ▼
     Murmur          麦克风 / 扬声器
```

`bin/mumbleut` 启动后先拉起 `--no-ui` 后端子进程，再通过 `exec` 替换为 `qmlscene`，使 Ubuntu Touch 的启动动画与前台窗口绑定到同一 PID；后端通过 `PR_SET_PDEATHSIG` 随 UI 退出。语音流完全在 Rust 进程内收发，不经过本地 HTTP。

### 音频管线

- **采集**：PulseAudio 以 48 kHz 立体声按 20 ms 分片采集，混成单声道后编码为 20 ms Opus 帧（按 Mumble 10 ms 时间轴步进 `+2`）。按需开关采集流：PTT 仅按住时开麦，VAD 与持续发送在未闭麦时保持采集。
- **播放**：按说话人维护基于 `frame_number` 排序的抖动缓冲，支持 10/20/40/60/120 ms 可变 Opus 帧长解码，经 per-speaker PCM 队列按 20 ms 分块送入 PulseAudio（约 80 ms 播放缓冲，由声卡硬件时钟驱动，无软件二次节拍漂移）。
- **抗抖动与丢包隐藏**：每段讲话重新预缓冲（6 包或 120 ms 上限），连续丢包使用 Opus PLC 隐藏，上限约 100 ms。
- **Ubuntu Touch 音频路由**：设置 `media.role=phone`，并自动解除系统 stream-restore 对播放流（`MumbleuT voice out`）的默认静音。

### 协议实现

- **控制通道**：TLS（`rustls` + `ring`），帧格式 `[u16 type][u32 length][protobuf]`。
- **语音通道**：OCB2-AES128（移植自官方 `CryptStateOCB2`），支持连续解密失败后主动发起 `CryptSetup` nonce 重同步；TCP `UDPTunnel` 复用 TLS 直接传输明文音频帧。
- **版本兼容**：根据服务端 `Version`（优先 `version_v2`，回退 `version_v1`）自动在 Mumble 1.5 Protobuf UDP 与 1.3/1.4 Legacy UDP 之间切换。

## 目录结构

```
crates/
  proto/      Mumble protobuf 子集、TCP 帧与 UDP 语音/Ping 编解码
  crypt/      OCB2-AES128 CryptState 与 nonce 窗口
  protocol/   TLS 控制连接、UDP/TCP 语音收发、探活与 TOFU 校验
  audio/      PulseAudio + libopus，三态采集、排序抖动缓冲与 PLC
  client/     书签与设置持久化、频道树、会话状态与 mock 模式
  ut/         本地 JSON API、qmlscene 启动器与 UITK QML 前端
ut/           Click 打包配置与构建/安装/验收脚本
docs/         Ubuntu Touch 工具链与移植笔记
```

## 构建与验收

工具链位于设备 `$HOME/Env`（userdata），不修改只读 rootfs，详见 `docs/ubuntu-touch.md`。

```sh
. ~/Env/env.sh          # 加载 rustc/cargo 与 sysroot
ut/build.sh             # 运行全部 crate 单测并打包 .click
ut/install.sh           # 用户范围安装（pkcon）
ut/verify.sh            # 端到端构建、安装、无头冒烟与持久化验收
```

打包产物位于 `ut/dist/com.tooktang.mumbleut_<version>_armhf.click`。

### 本地无头冒烟

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software MUMBLEUT_DUMP_TREE=1 \
  ./target/release/mumbleut --mock-server --smoke-test 8
```

## 使用说明

1. 点击右上角 **+** 添加 Murmur 服务器（主机、端口、用户名及可选密码/令牌）。
2. 点击服务器卡片连接；首次连接需核对服务器证书 SHA-256 指纹并点击「信任并连接」。
3. 进入频道页后，点按频道名切换频道，点顶栏图标可打开聊天或设置。
4. 在「设置 → 说话方式」中按需选择 **按键说话**、**语音激活** 或 **持续发送**。

> **后台保活提示**：Ubuntu Touch 会自动挂起后台 Click 应用。如需切后台持续通话，可在 **UT Tweak Tool → Apps → Prevent app suspension** 中勾选 `com.tooktang.mumbleut_MumbleuT`。通话期间界面默认保持亮屏。

## 已知限制

- 暂未实现：位置音频、私聊/耳语、ACL/Ban 管理、CELT/Speex、RNNoise 降噪、本地录音、公共服务器目录。
- AppArmor 会拦截 PulseAudio 共享内存（日志中 `shm_open Permission denied` 属正常现象，PulseAudio 会自动回退到 socket 传输）。

## 许可与致谢

- 本项目采用 **BSD-3-Clause** 许可，见 `LICENSE`。
- 协议定义与 OCB2-AES128 加密参考并移植自 [mumble-voip/mumble](https://github.com/mumble-voip/mumble)（BSD-3-Clause）。

## 版本记录

| 版本 | 变更说明 |
| --- | --- |
| 0.1.0 | 首个可用版本：服务器书签、TOFU 证书信任、频道树、PTT 与文本聊天 |
| 0.1.1–0.1.5 | 修复证书提示状态覆盖、修正 PulseAudio 采样布局、1.5 Protobuf UDP 与播放流自动解静音 |
| 0.1.6–0.1.8 | 初步抖动缓冲、预缓冲与 Opus PLC |
| 0.1.9 | 重构语音传输与音频管线：修复 `UDPTunnel` 误加密、10 ms 序号排序抖动缓冲与可变帧长解码、硬件时钟播放缓冲、持续 UDP 探活与 `CryptSetup` 重同步 |
| 0.1.10 | 按模式按需开关麦克风采集流并向前端暴露麦克风状态 |
| 0.1.11 | 完整区分按键说话 / 语音激活 / 持续发送三种发射模式，重构全套 UITK 界面与交互并重写文档 |
