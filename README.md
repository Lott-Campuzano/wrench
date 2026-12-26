<div align="center">

# Wrench

**A single-binary Rust installer and package manager that actually cleans up after itself.**  
Runs APT, pacman, Homebrew, and Chocolatey across OSes, and bans `npm`/`yarn`/`bun` in recipes because `pnpm` is the only adult in the room.

[![Docs](https://img.shields.io/badge/Docs-GitHub%20Pages-0ea5e9?style=flat-square&logo=githubpages&logoColor=white)](https://lott-campuzano.github.io/wrench/)
[![Releases](https://img.shields.io/github/v/release/Lott-Campuzano/wrench?style=flat-square&color=F97316)](https://github.com/Lott-Campuzano/wrench/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Single%20Binary-F97316?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![OS](https://img.shields.io/badge/OS-Windows%20%7C%20Linux%20%7C%20macOS-111827?style=flat-square)](#)
[![License](https://img.shields.io/badge/License-MIT-22c55e?style=flat-square)](LICENSE)

**English** · [Español (Full Manual)](docs/README.es.md) · [Web Docs](https://lott-campuzano.github.io/wrench/)

</div>

---

## Why Wrench?

- **Real native installers** for Windows, Linux, and macOS. No sketchy `curl | bash` one-liners or PowerShell acrobatics; it drops the binary in place, updates `PATH`, and verifies itself.
- **Actually uninstalls without leaving trash behind (`wrench self uninstall`):** wipes the binary, install folder (only if Wrench created it), `PATH` block, installed packages/environments, state, data, and cache.
- **5 audited recipes built right into the binary** with selective preflight (only installs what's missing).
- **Cross-OS package wrangling:** search, install, run, and remove stable packages from **APT**, **pacman**, **Homebrew** (formulae & casks), and **Chocolatey** from any OS via **WSL**, **Docker/Podman**, **Wine**, **Proton/umu**, **WSM/WSML**, **LSM**, or **Darling**.
- **Strict `pnpm`-only JS policy:** recipe validation outright rejects `npm`, `npx`, `yarn`, and `bun`.
- **Smart removal:** remembers which host dependencies it pulled in (like Wine) and asks whether you want to remove just the package or the whole environment.

## Install

Grab the executable installer for your machine from [**Releases**](https://github.com/Lott-Campuzano/wrench/releases/latest):

| Platform | Executable installer | Standalone binary |
| --- | --- | --- |
| Windows `x86_64` | `wrench-installer-windows-x86_64.exe` | `wrench-windows-x86_64.exe` |
| Linux `x86_64` | `wrench-installer-linux-x86_64` | `wrench-linux-x86_64` |
| macOS Intel | `wrench-installer-macos-x86_64` | `wrench-macos-x86_64` |
| macOS Apple Silicon | `wrench-installer-macos-aarch64` | `wrench-macos-aarch64` |

### Linux / macOS quick install

```sh
# Linux x86_64 (swap for wrench-installer-macos-aarch64 on Apple Silicon)
curl -fL -o wrench-installer-linux-x86_64   https://github.com/Lott-Campuzano/wrench/releases/latest/download/wrench-installer-linux-x86_64
chmod +x wrench-installer-linux-x86_64
./wrench-installer-linux-x86_64
```

On Windows, just double-click `wrench-installer-windows-x86_64.exe` (installs to `%LOCALAPPDATA%\Programs\wrench`, no admin prompt).

### Nuke it cleanly

```sh
wrench self uninstall            # asks before deleting
wrench self uninstall --dry-run  # preview only
wrench self uninstall --yes      # no prompts
```

## Usage

```bash
# Check built-in recipes, host runtimes & compatibility layers
wrench list [--json]
wrench doctor [--json]
wrench sources [--json]
wrench runtimes [--json]

# Install ecosystem recipes
wrench install nostalgia --stack react [--dir ./my-app] [--dry-run]
wrench install nostalgia --stack vanilla [--dry-run]
wrench install behemoth [--dry-run]
wrench install mini-cloud [--dry-run]
wrench install openmax [--dry-run]
wrench install oc-1-studio [--dry-run]

# Cross-ecosystem packages (APT, pacman, Homebrew, Chocolatey)
wrench pkg search git --source apt,choco [--limit 10] [--json]
wrench pkg info jq --source brew [--json]
wrench pkg install git --source apt [--backend native|wsl|container] [--dry-run]
wrench pkg install 7zip --source choco --backend wine --silent [--dry-run]
wrench pkg list [--json]
wrench pkg update [--source apt,choco] [--dry-run]
wrench remove <package-or-recipe>
```

## Built-in recipes (`registry/packages/`)

| Target | Repo | Branch | Preflight checks |
| --- | --- | --- | --- |
| `nostalgia` | `Lott-Campuzano/nostalgia-ui` | `main` | Node `>= 20`, `pnpm` required (`--stack react \| vanilla`) |
| `behemoth` | `Lott-Campuzano/behemoth` | `main` | Node `>= 22`, `pnpm` required, Playwright/Chromium, optional `ffmpeg` |
| `mini-cloud` | `Lott-Campuzano/mini-cloud` | `main` | PHP `>= 8.1` + `pdo_sqlite` (`pdo_mysql` optional) |
| `openmax` | `Lott-Campuzano/OpenMAX` | `master` | Python 3, `opencv-python`, `numpy`, Ableton Live 10-12 (Max for Live) |
| `oc-1-studio` | `Lott-Campuzano/oc1-studio` | `main` | Python `>= 3.10`, `textual >= 1.0`, system audio player |

Recipes are baked into the binary and validated against [`registry/schema.json`](./registry/schema.json) (or point `WRENCH_REGISTRY_DIR` at your own).

> For the complete Spanish manual (installer flags, architecture, dev build steps), see [`docs/README.es.md`](docs/README.es.md).

## License

MIT © 2026 [Lott Campuzano](https://github.com/Lott-Campuzano)
