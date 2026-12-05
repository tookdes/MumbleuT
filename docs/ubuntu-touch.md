# MumbleuT on Ubuntu Touch (16.04, armhf)

Click package for a Mumble voice client. The desktop Qt Widgets client is not
portable onto this image (Qt 6, glibc newer than 2.23, 1.8 GB RAM), so the UT
app uses the same pattern as MSToDo:

```
qmlscene (QML/UITK 1.3)  --HTTP-->  mumbleut (Rust)
        bin/mumbleut execs qmlscene so Unity's splash tracks the Mir surface
        the Rust backend is a --no-ui child, Pulse + Opus live in that process
```

## Package layout

| file | purpose |
| --- | --- |
| `ut/manifest.json` | click: `com.tooktang.mumbleut`, framework `ubuntu-sdk-16.04`, arch `armhf` |
| `ut/MumbleuT.desktop` | `Exec=bin/mumbleut` |
| `ut/apparmor/apparmor.json` | `ubuntu-sdk` + `networking` `audio` `microphone` `keep-display-on` |
| `crates/ut/qml/` | UITK front-end |
| `ut/build.sh` | tests + click |

## Building on-device

```sh
. ~/Env/env.sh
ut/build.sh
ut/install.sh
```

Headless smoke:

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software MUMBLEUT_DUMP_TREE=1 \
  target/release/mumbleut --mock-server --smoke-test 8
```

## Background calls

Click apps cannot write `com.canonical.qtmir lifecycle-exempt-appids`. During
a call the UI disables the screen saver; to keep the process running after
the shell backgrounds it, add `com.tooktang.mumbleut_MumbleuT` in UT Tweak
Tool → Apps → Prevent app suspension.
