# 🌅 SunSky

An ultra-lightweight, smooth **Dynamic Island** desktop utility for **Windows** and **Linux**, built with **Rust** and **egui**.

## ✨ Highlights
- **Smooth Animations:** `ease_out_cubic` motion that expands on hover and collapses after 350ms.
- **Cross-Platform Media Controls:** Control music playback directly from the island (Win32 API on Windows, MPRIS2 on Linux).
- **Tasks & Pomodoro:** Built-in focus timer and quick task management.
- **System Tray Integration:** Quick menu (*Show / Hide Island*, *Pin / Unpin*, *Settings*, *Quit SunSky*).
- **Lightweight & Fast:** Compiled into a single native Rust executable with minimal RAM/CPU usage.

---

## 📦 Installation

Download the latest installers from the **[Releases](https://github.com/KAYPC1405/SunSky/releases)** page.

### 🪟 Windows (`.msi`)
1. Download **`sunsky-windows-0.1.0-x86_64.msi`**.
2. Run the `.msi` installer and follow the setup wizard.
3. During installation, you can choose to:
   - Create **Desktop** & **Start Menu** shortcuts.
   - Enable **Start with Windows** to launch SunSky automatically on boot.

> **Note:** If you don't see the SunSky icon on the taskbar, click the **`^`** arrow (system tray next to the Windows clock) and drag it out to pin it.

### 🐧 Linux (`.deb` / Arch `PKGBUILD`)
```bash
# Ubuntu / Linux Mint / Debian (download sunsky-linux_0.1.0-1_amd64.deb from Releases first)
sudo dpkg -i sunsky-linux_0.1.0-1_amd64.deb
sudo apt-get install -f   # install missing dependencies if needed

# Arch Linux (PKGBUILD)
git clone [https://github.com/KAYPC1405/SunSky.git](https://github.com/KAYPC1405/SunSky.git)
cd SunSky
makepkg -si
```

---

## 🛠️ Build from Source

### Prerequisites
- [Rust](https://rustup.rs/) (`stable`)

### Windows
```powershell
git clone [https://github.com/KAYPC1405/SunSky.git](https://github.com/KAYPC1405/SunSky.git)
cd SunSky
cargo build --release
```
*(Optional: install `cargo-wix` via `cargo install cargo-wix` and run `cargo wix` to build the `.msi` installer.)*

### Linux (Ubuntu / Linux Mint / Debian)
```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config \
  libdbus-1-dev libx11-dev libxkbcommon-dev \
  libgl1-mesa-dev libgtk-3-dev \
  libayatana-appindicator3-dev libxdo-dev

git clone [https://github.com/KAYPC1405/SunSky.git](https://github.com/KAYPC1405/SunSky.git)
cd SunSky
cargo build --release
```
*(Optional: install `cargo-deb` via `cargo install cargo-deb` and run `cargo deb` to generate the `.deb` package in `target/debian/`.)*

### Arch Linux
```bash
sudo pacman -S --needed base-devel pkgconf dbus libx11 libxkbcommon mesa gtk3 libayatana-appindicator xdotool
cargo build --release
```

---

## ⚙️ CI/CD
Builds are automated via **GitHub Actions** (`.github/workflows/build.yml`). Pushing a version tag (`v*`) automatically compiles and attaches both `.msi` (Windows) and `.deb` (Linux) installers to the GitHub Release.
