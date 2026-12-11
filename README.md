<div align="center">

<img src="assets/icon/icon_256.png" width="128" alt="SwitchDrop icon">

# SwitchDrop

**Drag and drop games and files onto your Nintendo Switch from macOS, over a USB cable.**

Free, fast and 100% open source. A native alternative to MacDroid and OpenMTP.

[![Build & Release](https://github.com/andre-moniz-morais/moraislabs-switch-drop/actions/workflows/release.yml/badge.svg)](https://github.com/andre-moniz-morais/moraislabs-switch-drop/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/andre-moniz-morais/moraislabs-switch-drop?color=ff4f62)](https://github.com/andre-moniz-morais/moraislabs-switch-drop/releases/latest)
![Platform](https://img.shields.io/badge/platform-macOS%2011%2B-lightgrey)
![Rust](https://img.shields.io/badge/made%20with-Rust-orange)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<img src="docs/screenshot-main.png" width="820" alt="SwitchDrop main window">

</div>

---

## Why SwitchDrop exists

I needed to copy games to my Nintendo Switch over MTP, and **macOS has no native support for the MTP protocol**. The usual options didn't work for me:

- **OpenMTP** is free, but it was unreliable with the Switch: dropped connections and transfers that stalled halfway.
- **MacDroid** works, but it's a paid subscription once the trial ends.

So I wrote my own. SwitchDrop is a small native app that talks MTP directly over USB, works well with the Switch, and is completely free and open source.

## Features

- 🖱️ **Drag and drop** files *and* whole folders. Folder structure is recreated on the Switch.
- ⚡ **Fast, streamed transfers** with 1 MiB USB blocks and several requests in flight.
- 📦 **Files larger than 4 GB** (big `.xci` / `.nsp` dumps) are supported.
- 🗂️ **Browse the Switch's storages**, such as DBI's *SD Card install*, *NAND install* and *SD Card*, with free space shown for each.
- 📊 **Per-file and overall progress**, with automatic retry of failed files on the next send.
- 🔁 **Replaces existing files** with the same name.
- 🧹 **Deals with `ptpcamerad` for you.** It's the macOS daemon that grabs MTP devices and blocks every other app (see [How it works](#how-it-works)).
- 🦀 **Pure Rust.** There's no libmtp, libusb, kernel extension or driver to install.

## Download

Get the latest build from the [**Releases**](https://github.com/andre-moniz-morais/moraislabs-switch-drop/releases/latest) page:

| File | Description |
|---|---|
| `SwitchDrop-x.y.z-macOS-universal.dmg` | Open it and drag **SwitchDrop** into **Applications** |
| `SwitchDrop-x.y.z-macOS-universal.zip` | The same app, zipped |
| `switchdrop-x.y.z-macos-universal.tar.gz` | The bare executable, without the `.app` wrapper |

Every build is **universal**: it runs natively on both Apple Silicon and Intel Macs, on macOS 11 or later.

### First launch

SwitchDrop isn't signed with a paid Apple Developer ID, so Gatekeeper blocks it the first time you open it. To allow it, either:

1. Open the app once, then go to **System Settings → Privacy & Security** and click **Open Anyway**, or
2. Run this in Terminal:
   ```bash
   xattr -dr com.apple.quarantine /Applications/SwitchDrop.app
   ```

## How to use

<img src="docs/screenshot-connect.png" width="620" alt="Connect screen" align="right">

1. On the Switch, start an **MTP responder**. In DBI, that's *Run MTP responder*.
2. Plug the Switch into your Mac with a USB cable that carries data.
3. Quit **MacDroid**, **OpenMTP**, **Image Capture** and **Photos**, because only one app at a time can own the device.
4. Open SwitchDrop, pick the device and press **Connect**.
5. Choose a storage on the left. For example, DBI's *SD Card install* installs games as they arrive.
6. Drop files or folders anywhere on the window. That's it.

If you see *"Another program is using the Switch"*, press **Connect as admin**. SwitchDrop will ask for your Mac password so it can keep `ptpcamerad` out of the way.

<br clear="right">

## Build from source (macOS)

### 1. Install the prerequisites

```bash
# Apple command line tools (compiler and linker)
xcode-select --install

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

### 2. Clone and run

```bash
git clone https://github.com/andre-moniz-morais/moraislabs-switch-drop.git
cd moraislabs-switch-drop
cargo run --release
```

The first build takes a few minutes, and later ones are quick. The binary is written to `target/release/switchdrop`.

### 3. Create `SwitchDrop.app`

```bash
cargo install cargo-bundle
cargo bundle --release
cp -R target/release/bundle/osx/SwitchDrop.app /Applications/
```

### 4. Optional: build a universal binary (Apple Silicon + Intel)

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
cargo bundle --release --target aarch64-apple-darwin

APP=target/aarch64-apple-darwin/release/bundle/osx/SwitchDrop.app
lipo -create -output "$APP/Contents/MacOS/switchdrop" \
  target/aarch64-apple-darwin/release/switchdrop \
  target/x86_64-apple-darwin/release/switchdrop
codesign --force --deep --sign - "$APP"
```

This is exactly what the [release workflow](.github/workflows/release.yml) does.

### Other handy commands

```bash
cargo test                                         # protocol serialization tests
SWITCHDROP_DEMO=1 cargo run --features demo        # UI with sample data (no Switch needed)
pip install cairocffi && python3 scripts/make_icon.py   # regenerate the icon set
```

## How it works

MTP is PTP over USB. Messages are sent as *containers*: a 12-byte header (`length`, `type`, `code`, `transaction id`) followed by parameters or data. SwitchDrop implements the handful of operations it needs in [`src/mtp.rs`](src/mtp.rs), on top of [`nusb`](https://crates.io/crates/nusb), which talks to IOKit directly:

| Step | MTP operations |
|---|---|
| Connect | `GetDeviceInfo` → `OpenSession` |
| List storages | `GetStorageIDs` → `GetStorageInfo` |
| Browse folders | `GetObjectHandles` → `GetObjectInfo` |
| Create a folder | `SendObjectInfo` (format *Association*) |
| Send a file | `SendObjectInfo` → `SendObject` (streamed data phase) |
| Replace a file | `DeleteObject` |

A few details make the difference between "works" and "works reliably":

- **Aligned USB writes.** Every block except the last one is a multiple of the USB packet size. A short packet would tell the Switch that the file ended early.
- **Zero-length packet.** When a transfer ends exactly on a packet boundary, an empty packet marks the end.
- **Files larger than 4 GB.** MTP size fields are 32-bit, so they're set to `0xFFFFFFFF` and the data phase runs until the transfer ends.
- **`ptpcamerad`.** macOS starts this daemon for Image Capture and Photos, and it claims every PTP/MTP device exclusively (`kIOReturnExclusiveAccess`, `0xe00002c5`). Killing it once isn't enough because launchd restarts it immediately. While connecting, SwitchDrop stops it every 100 ms and keeps trying to claim the interface. Once the interface is claimed, the daemon can't take it back. *Connect as admin* runs the same loop as root.

The UI is built with [egui](https://github.com/emilk/egui). All USB work runs on a background thread that talks to the UI through channels, so the window never freezes during a transfer.

## Project structure

```
src/
├── main.rs     app state, USB worker thread, views
├── mtp.rs      minimal MTP/PTP client over USB
├── theme.rs    colours, fonts and custom widgets
└── demo.rs     sample data for screenshots (feature "demo")
assets/         app icon and Inter font
scripts/        icon generator
.github/        build & release pipeline
```

## Troubleshooting

| Problem | Fix |
|---|---|
| *No MTP device found* | Make sure the MTP responder is running on the Switch and try another cable, since charge-only cables don't carry data. Tick **Show all USB devices** to see everything that's connected. |
| *Another program is using the Switch* | Quit MacDroid (check the menu bar too), OpenMTP, Photos and Image Capture, then use **Connect as admin**. The error lists the processes it suspects. |
| A transfer fails halfway | Disconnect, restart the MTP responder on the Switch and connect again. Failed files are marked and resent the next time you press **Send**. |
| *Storage full* / *object too large* | The destination is out of space, or it's a FAT32 card and the file is larger than 4 GB. Installing through DBI's install storages avoids the FAT32 limit. |

## Releasing

Releases are published by the pipeline. Bump `version` in `Cargo.toml` and push to `main`: once the build passes, the workflow creates the `vX.Y.Z` tag and a GitHub release with the `.dmg`, the `.zip`, the bare executable and SHA-256 checksums. Pushes that keep the same version don't publish anything new.

Pushing a matching tag (`git tag v1.0.1 && git push origin v1.0.1`) works too.

## License

SwitchDrop is released under the [MIT License](LICENSE). It bundles the [Inter](https://rsms.me/inter/) typeface, which is licensed under the [SIL Open Font License](assets/fonts/OFL.txt).

> SwitchDrop is an independent project and is not affiliated with, endorsed by or sponsored by Nintendo. "Nintendo Switch" is a trademark of Nintendo. Only transfer content you have the right to use.

<div align="center"><sub>Made with ❤️ and 🦀 by <a href="https://github.com/andre-moniz-morais">MoraisLabs</a></sub></div>
