<p align="center">
  <img src="docs/brand/banner-memocho.png" alt="Memocho text editor" width="90%">
</p>

<div align="center">

[![Release](https://img.shields.io/badge/release-1.0.0-green)](https://github.com/TheKeiki/Memocho/releases/tag/v1.0.0)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Toolkit](https://img.shields.io/badge/toolkit-GPUI_Kit-orange)](https://gpui-kit.com/)

</div>

<p align="center"><b>English</b> · <a href="README.es.md">Español</a></p>

# Memocho

A modern, lightweight text editor with a familiar design for Linux and macOS.

Memocho is **based on [Notepads](https://github.com/0x7c13/Notepads) by 0x7c13** and reimagines it in Rust, for Linux distributions and macOS.

## Features

* A design Windows users already know.
* Stupidly fast and lightweight.
* Launch it from the command line by typing `memocho` or `memocho path/to/file`.
* Multi-line editing: several cursors at once.
* Extended search.
* Web search.
* Built-in live Markdown preview.
* Built-in diff viewer (preview your changes).
* Session autosave, unsaved text included, and several windows.

## Screenshots

<p align="center">
  <img src="docs/screenshots/screen-1.png" alt="Memocho main window" width="90%">
</p>
<p align="center">
  <img src="docs/screenshots/screen-2.png" alt="Markdown preview" width="90%">
</p>
<p align="center">
  <img src="docs/screenshots/screen-3.png" alt="Changing the color theme" width="90%">
</p>

## Keyboard shortcuts

| Action | Linux | macOS |
|---|---|---|
| New tab | `Ctrl+N` or `Ctrl+T` | `Cmd+N` or `Cmd+T` |
| New window | `Ctrl+Shift+N` | `Cmd+Shift+N` |
| Go to tab 1 to 9 | `Ctrl+1` to `Ctrl+9` | `Cmd+1` to `Cmd+9` |
| Add a cursor | `Alt` + click | `Option` + click |
| Markdown preview | `Alt+P` | `Option+P` |
| View changes | `Alt+D` | `Option+D` |

The full list is in [Keyboard shortcuts](docs/shortcuts.md). On some Macs, `F2` and `F5` are used together with `fn`.

## Installing on macOS

Memocho requires macOS 15 Sequoia or later. It runs on Macs with Apple silicon and Intel.

1. Download `Memocho-1.0.0.dmg` from [Releases](https://github.com/TheKeiki/Memocho/releases).
2. Open it and drag **Memocho** to the **Applications** folder.

### The first time you open it

Memocho is not notarized by Apple, because that requires a paid developer account. That is why macOS blocks it the first time and says it cannot check whether it contains malicious software. To allow it:

1. Open Memocho from **Applications**. When the warning appears, click **Done**. Do not choose **Move to Trash**.
2. Go to the Apple menu → **System Settings** → **Privacy & Security**.
3. Scroll down to **Security**. Next to the message about Memocho, click **Open Anyway**.
4. Confirm and enter your Mac password.

You only have to do this once; from then on Memocho opens with a double click, like any other app. macOS may ask again when you install a new version.

- **The button is not there?** Try to open Memocho again and go back to that screen. Apple only shows it for about an hour after each attempt.
- **Is it a work or school Mac?** The administrator may not allow apps that are not notarized.

Do this only if you downloaded Memocho from this repository. Apple explains the process in [Safely open apps on your Mac](https://support.apple.com/en-us/102445). If you would rather not, you can also build it from source: with Xcode and [Rust](https://rustup.rs) installed, run `./scripts/bundle-dev-macos.sh`.

## Installing on Linux

Memocho runs on Wayland and needs a Vulkan driver, which nearly every desktop distribution already includes.

| Your distribution | Recommended option |
|---|---|
| Nobara 44, Fedora 44 or later | RPM |
| Any other | Flatpak, or build it |

Download the RPM or the Flatpak from [Releases](https://github.com/TheKeiki/Memocho/releases).

### Fedora and Nobara

```bash
sudo dnf install ./memocho-1.0.0-1.fc44.x86_64.rpm
```

To uninstall it:

```bash
sudo dnf remove memocho
```

### Flatpak, for any distribution

If your distribution does not come with Flatpak, follow the steps at [flatpak.org](https://flatpak.org/setup/) first. Then:

```bash
flatpak install --user ./memocho-1.0.0.flatpak
```

The Flatpak can only reach your home folder. Files outside it, such as those on a USB drive, open and save through the file dialog, but cannot be renamed from Memocho.

To uninstall it along with its settings and session:

```bash
flatpak uninstall --user --delete-data io.github.TheKeiki.Memocho
```

### Building from source

You need Rust 1.100 or later. First install what your distribution needs.

**Fedora and Nobara**

```bash
sudo dnf install git rust cargo gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel freetype-devel fontconfig-devel desktop-file-utils
```

**Debian 13 and Ubuntu 24.04 or later**

The Rust in their repositories is older than Memocho requires, so it is installed with `rustup`.

```bash
sudo apt install git rustup build-essential pkg-config libxkbcommon-dev libwayland-dev libfreetype-dev libfontconfig-dev desktop-file-utils
```

```bash
rustup default stable
```

**Arch**

```bash
sudo pacman -Syu --needed git rust base-devel libxkbcommon wayland freetype2 fontconfig desktop-file-utils
```

**openSUSE Tumbleweed**

```bash
sudo zypper install git rust cargo gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel freetype2-devel fontconfig-devel desktop-file-utils
```

Then, on any of them:

```bash
git clone https://github.com/TheKeiki/Memocho.git
```

```bash
cd Memocho && ./scripts/install-dev-linux.sh
```

This builds Memocho and adds it to your applications menu, for your user only. Do not delete the `Memocho` folder, because the program stays there. To remove it from the menu:

```bash
./scripts/install-dev-linux.sh --remove
```

## Credits and license

- Memocho © 2026 Keiki.
- Based on [Notepads](https://github.com/0x7c13/Notepads) © 2019-2024 Jackie (Jiaqi) Liu

MIT License. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
