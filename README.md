<div align="center">

# Wrench

**Cross-platform single-binary executable installer and multi-ecosystem package manager written in Rust — with zero-trace uninstall and strict `pnpm`-only JS security validation.**

[![Documentation](https://img.shields.io/badge/Docs-GitHub%20Pages-0ea5e9?style=flat-square&logo=githubpages&logoColor=white)](https://lott-campuzano.github.io/wrench/)
[![Releases](https://img.shields.io/github/v/release/Lott-Campuzano/wrench?style=flat-square&color=F97316)](https://github.com/Lott-Campuzano/wrench/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Single%20Binary-F97316?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/OS-Windows%20%7C%20Linux%20%7C%20macOS-111827?style=flat-square)](#)
[![License](https://img.shields.io/badge/License-MIT-22c55e?style=flat-square)](LICENSE)

**English** · [Español (Full Reference)](docs/README.es.md) · [Web Docs](https://lott-campuzano.github.io/wrench/)

</div>

---

## Highlights

- **Native executable installers** for Windows, Linux, and macOS — no `curl | sh` or PowerShell scripts required. Installs Wrench into your `PATH` and self-verifies.
- **Zero-trace uninstall (`wrench self uninstall`):** Cleanly removes the binary, Wrench-created install directories, `PATH` entries, installed packages/environments, recipe directories, state, and cache.
- **Audited embedded recipes:** Installs 5 verified open-source projects from the built-in registry with selective preflight checks.
- **Cross-OS package management:** Search, install, run, and remove stable packages from **APT**, **pacman**, **Homebrew** (formulae & casks), and **Chocolatey** on any host OS using automatic compatibility layers (**WSL**, **Docker/Podman**, **Wine**, **Proton/umu**, **WSM/WSML**, **LSM**, **Darling**).
- **Security-first JavaScript policy:** Enforces **`pnpm` exclusively** in recipe validation (`npm`, `npx`, `yarn`, and `bun` are rejected).
- **Dependency-aware removal:** Tracks host dependencies installed by Wrench and lets you remove either the package alone or its entire environment.

---

## Installation

Download the native executable installer from [**GitHub Releases**](https://github.com/Lott-Campuzano/wrench/releases/latest):

| Platform | Executable Installer | Standalone Binary |
| --- | --- | --- |
| Windows `x86_64` | `wrench-installer-windows-x86_64.exe` | `wrench-windows-x86_64.exe` |
| Linux `x86_64` | `wrench-installer-linux-x86_64` | `wrench-linux-x86_64` |
| macOS Intel | `wrench-installer-macos-x86_64` | `wrench-macos-x86_64` |
| macOS Apple Silicon | `wrench-installer-macos-aarch64` | `wrench-macos-aarch64` |

### Quick CLI Install (Linux / macOS)

```sh
# Linux x86_64 (use wrench-installer-macos-aarch64 on Apple Silicon)
curl -fL -o wrench-installer-linux-x86_64   https://github.com/Lott-Campuzano/wrench/releases/latest/download/wrench-installer-linux-x86_64
chmod +x wrench-installer-linux-x86_64
./wrench-installer-linux-x86_64
```

On Windows, double-click `wrench-installer-windows-x86_64.exe` (installs to `%LOCALAPPDATA%\Programs\wrench` without admin privileges).

### Complete Uninstall

```sh
wrench self uninstall            # interactive confirmation
wrench self uninstall --dry-run  # preview without changes
wrench self uninstall --yes      # non-interactive
```

---

## Usage

```bash
# Inspect audited recipes, host runtimes & compatibility layers
wrench list [--json]
wrench doctor [--json]
wrench sources [--json]
wrench runtimes [--json]

# Install audited ecosystem recipes (selective preflight)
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

---

## Audited Registry Recipes (`registry/packages/`)

| Target | Repository | Branch | Key Preflight Requirements |
| --- | --- | --- | --- |
| `nostalgia` | `Lott-Campuzano/nostalgia-ui` | `main` | Node `>= 20`, `pnpm` required (`--stack react \| vanilla`) |
| `behemoth` | `Lott-Campuzano/behemoth` | `main` | Node `>= 22`, `pnpm` required, Playwright/Chromium, optional `ffmpeg` |
| `mini-cloud` | `Lott-Campuzano/mini-cloud` | `main` | PHP `>= 8.1` + `pdo_sqlite` (optional `pdo_mysql`) |
| `openmax` | `Lott-Campuzano/OpenMAX` | `master` | Python 3, `opencv-python`, `numpy`, Ableton Live 10–12 (Max for Live) |
| `oc-1-studio` | `Lott-Campuzano/oc1-studio` | `main` | Python `>= 3.10`, `textual >= 1.0`, system audio player |

Recipes are embedded in the binary and validated against [`registry/schema.json`](./registry/schema.json) (overridable via `WRENCH_REGISTRY_DIR`).

> For the full Spanish architecture guide, installer options, and developer build instructions, see [`docs/README.es.md`](docs/README.es.md).

## License

MIT © 2026 [Lott Campuzano](https://github.com/Lott-Campuzano)
