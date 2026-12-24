# Wrench

**Wrench** *(reemplaza a Venus)* es el instalador en un solo comando, el gestor de paquetes multi-ecosistema y la base del ecosistema **Nostalgia UI** y proyectos abiertos de **Lott Campuzano**. Está escrito en **Rust** y se distribuye como un único binario para **Windows, Linux y macOS**.

> **Regla estricta de versionado:** `wrench` vive en un repositorio independiente y **no hereda la numeración de versiones ni releases de La Freqüencia** (su versión nunca empieza por `3.`).

---

## Qué hace

- Instala las **5 recetas auditadas** del registry embebido con preflight selectivo (solo instala lo que falte).
- Instala, busca, ejecuta y desinstala **paquetes estables** de **APT** (Debian/Ubuntu), **pacman** (Arch Linux), **Homebrew** (fórmulas y casks) y **Chocolatey**, sin importar en qué sistema operativo estés.
- Usa **capas de compatibilidad** cuando el gestor no es nativo del host: **WSL**, **contenedores** (Docker/Podman), **Wine**, **Proton/umu**, **WSM** (`mxhm11cr/WSM`, Windows Subsystem for macOS), **WSML** (WSM-Linux), **LSM** y **Darling**.
- Registra cada paquete, su entorno y las dependencias del host que Wrench instaló (p. ej. Wine) para poder **desinstalar limpiamente**.
- Pregunta si quieres desinstalar **solo el paquete** o **todo el entorno de paquetes y dependencias**, y muestra qué otros paquetes dependen de ese entorno o paquete.

---

## Instalación

Los instaladores descargan el binario del release oficial de GitHub, verifican su checksum SHA-256, lo instalan en tu `PATH` y comprueban que `wrench` quede funcional (`wrench --version` y `wrench list --json`).

### Windows (PowerShell 5.1+)

```powershell
# Desde una copia local del repositorio:
powershell -NoProfile -ExecutionPolicy Bypass -File installers\install.ps1

# O con el wrapper .cmd:
installers\install.cmd
```

Instala en `%LOCALAPPDATA%\Programs\wrench`, agrega ese directorio al `PATH` del usuario y funciona aunque no tengas Chocolatey ni permisos de administrador.

Parámetros opcionales:

```powershell
.\installers\install.ps1 -Version v0.1.0 -InstallDir C:\tools\wrench
```

### Linux y macOS

```sh
# Desde una copia local del repositorio:
sh installers/install.sh

# O directamente desde GitHub:
curl -fsSL https://raw.githubusercontent.com/Lott-Campuzano/wrench/main/installers/install.sh | sh
```

Instala en `~/.local/bin/wrench`, agrega ese directorio al `PATH` de tu shell (`.bashrc`, `.zshrc`, `.profile` o `config.fish`) y en macOS elimina el atributo de cuarentena.

Variables opcionales para `install.sh`:

| Variable | Descripción | Por defecto |
|---|---|---|
| `WRENCH_VERSION` | Etiqueta del release a instalar (`latest` o `vX.Y.Z`) | `latest` |
| `WRENCH_INSTALL_DIR` | Directorio de instalación | `~/.local/bin` |
| `WRENCH_LOCAL_BIN` | Instala un binario `wrench` local ya compilado (sin red) | — |

Para Windows, `install.ps1` acepta las variables equivalentes `WRENCH_VERSION`, `WRENCH_INSTALL_DIR` y `WRENCH_LOCAL_BIN`.

---

## Uso

```bash
# Listar las recetas auditadas disponibles
wrench list [--json]

# Diagnosticar runtimes, herramientas, validez del registry y capas de compatibilidad
wrench doctor [--json]

# Mostrar fuentes soportadas y runtimes/layers detectados en este host
wrench sources [--json]
wrench runtimes [--json]

# Instalar una receta (con preflight selectivo; --dry-run no ejecuta nada)
wrench install nostalgia --stack react [--dir ./mi-proyecto] [--dry-run] [--json]
wrench install nostalgia --stack vanilla [--dry-run]
wrench install behemoth [--dry-run]
wrench install mini-cloud [--dry-run]
wrench install openmax [--dry-run]
wrench install oc-1-studio [--dry-run]

# Paquetes: buscar, ver información, instalar, listar, actualizar y ejecutar
wrench pkg search git --source apt,choco [--limit 10] [--json]
wrench pkg info jq --source brew [--json]
wrench pkg install git --source apt [--version X] [--backend native|wsl|container] [--dry-run] [--json]
wrench pkg install 7zip --source choco --backend wine --silent [--dry-run]
wrench pkg install firefox --source brew [--backend wsm|wsm-linux|lsm|darling] [--dry-run]
wrench pkg list [--json]
wrench pkg update [--source apt,choco] [--backend ...] [--dry-run] [--json]
wrench pkg exec apt --backend wsl -- apt-cache policy git

# Desinstalar paquetes o recetas
wrench remove <paquete-o-receta>
wrench pkg remove <paquete> [--source ...] [--package-only | --environment] [--force] [--dry-run] [--json]
wrench uninstall <paquete-o-receta>   # alias de remove
```

`wrench install <target>` usa la receta cuando `<target>` existe en el registry y no se pasan flags de paquete (`--source`, `--version`, `--backend`, `--silent`). En caso contrario se comporta como `wrench pkg install`.

El flag global `--json` produce salida legible por máquinas.

---

## Recetas auditadas (`registry/packages/`)

| Target | Repositorio real auditado | Rama | Requisitos clave verificados en preflight |
|---|---|---|---|
| `nostalgia` | `Lott-Campuzano/nostalgia-ui` *(núcleo + `packages/react-nostalgia` + `packages/nostalgia-css`)* | `main` | Node `>= 20`, gestor JS (`pnpm`/`npm`/`bun`) |
| `behemoth` | `Lott-Campuzano/behemoth` | `main` | Node `>= 22`, Playwright/Chromium, `ffmpeg` opcional |
| `mini-cloud` | `Lott-Campuzano/mini-cloud` | `main` | PHP `>= 8.1` + extensión `pdo_sqlite` (`pdo_mysql` opcional) |
| `openmax` | `Lott-Campuzano/OpenMAX` | `master` | Python 3 + `opencv-python` + `numpy` + Ableton Live 10–12 (Max for Live) |
| `oc-1-studio` | `Lott-Campuzano/oc1-studio` | `main` | Python `>= 3.10`, `textual>=1.0`, reproductor de audio del sistema |

Las recetas van **embebidas en el binario** (`include_str!`). Se pueden sobrescribir con `WRENCH_REGISTRY_DIR=/ruta/registry` o mediante el directorio explícito; en todos los casos se validan contra [`registry/schema.json`](./registry/schema.json).

### Selector React vs. Vanilla (para `nostalgia`)

Cuando instalas `nostalgia` (todo alojado en el repositorio único **`Lott-Campuzano/nostalgia-ui`**), Wrench pregunta (o acepta `--stack react | vanilla`):

- **`react`**: activa el núcleo + `packages/react-nostalgia` + motor de animaciones **Audaz** *(basado en Framer Motion / Motion, MIT)* + **Nostalgia Tailwind Engine** *(basado en Tailwind CSS, Tailwind Labs Inc., MIT — sin instalar `tailwindcss` ni `framer-motion` externos)*.
- **`vanilla`**: activa el núcleo + `packages/nostalgia-css` + motor **Audaz** en CSS `linear()` + **runtime JIT de Nostalgia Tailwind Engine** en JS vanilla *(sin React ni dependencias externas)*.

---

## Paquetes: fuentes, formatos y backends

Solo se aceptan **canales estables** de cada fuente: se descartan suites/repositorios `unstable`, `testing`, `sid`, `staging`, `alpha`, `beta`, `rc`, `preview`, `nightly`, etc., y también versiones prerelease (`1.2.3-beta`, `2.0rc1`, `v1preview3`, …).

| Fuente | Gestor / formato | Origen |
|---|---|---|
| `apt` | `apt-get` / `apt-cache` (`.deb`, formato `system`) | Debian/Ubuntu Linux |
| `pacman` | `pacman` (formato `system`) | Arch Linux |
| `brew` | `brew` fórmulas (`formula`) y casks (`cask`) | macOS / Linuxbrew |
| `choco` | `choco` (`.nupkg` con instaladores Windows) | Windows |

### Matriz de resolución automática (`--backend auto`)

| Fuente / formato | Windows | Linux | macOS |
|---|---|---|---|
| `apt` | WSL (Debian/Ubuntu) → contenedor (Docker/Podman) | **Native** (APT) → contenedor | contenedor (Docker/Podman) |
| `pacman` | WSL (distro Arch) → contenedor | **Native** (pacman) → contenedor | contenedor (Docker/Podman) |
| `brew` fórmula | WSL (Linuxbrew) | **Native** (Linuxbrew) | **Native** (Homebrew) |
| `brew` cask | **WSM** (`mxhm11cr/WSM`) | **WSML** → LSM → Darling | **Native** (Homebrew) |
| `choco` | **Native** (Chocolatey) | **Wine** (auto-aprovisionado vía APT/pacman) → Proton | **Wine** (auto-aprovisionado vía Homebrew) → Proton |

Detalles de las capas de compatibilidad:

- **WSL**: usa la distro adecuada (Debian/Ubuntu para APT, Arch para pacman, Linuxbrew para fórmulas). Se puede forzar con `WRENCH_WSL_DISTRO` o `--backend wsl`.
- **Contenedores**: usa Docker o Podman (`WRENCH_CONTAINER_RUNTIME`). Los paquetes viven en un contenedor persistente por fuente (`wrench-<fuente>-stable`) con `apt-get`/`pacman`; `pkg exec` ejecuta comandos dentro de él.
- **Wine**: descarga el `.nupkg` de Chocolatey, extrae el instalador `.exe`/`.msi` y lo ejecuta en un prefijo propio de Wrench (`wineboot` + `wine msiexec /i ... /qn` o instalador con `/S` opcional). Si falta Wine en Linux/macOS y hay APT, pacman o Homebrew, Wrench lo instala como **dependencia del host** y la registra para eliminarla después si ya no se usa. También se puede usar con `--backend wine`/`--backend proton`.
- **Proton / umu**: usa Proton de Steam o `umu-run` (`WRENCH_PROTON_BIN`).
- **WSM** ([`mxhm11cr/WSM`](https://github.com/mxhm11cr/WSM)): capa macOS en Windows; Wrench invoca `wsm.exe <artefacto>` (override con `WRENCH_WSM_BIN` o `WRENCH_WSM_CMD`).
- **WSML** ([`akitaonrails/WSM-Linux`](https://github.com/akitaonrails/WSM-Linux)): capa macOS en Linux; `wsml open <archivo>` (`WRENCH_WSML_BIN`).
- **LSM** ([`janoschbl/LSM`](https://github.com/janoschbl/LSM)): capa macOS en Linux; `lsm install <archivo>` (`WRENCH_LSM_BIN`).
- **Darling** ([`darlinghq/darling`](https://github.com/darlinghq/darling)): traducción de binarios macOS en Linux; `darling open <archivo>` o `darling shell installer -pkg <archivo> -target /` (`WRENCH_DARLING_BIN`).

`wrench runtimes` y `wrench doctor` muestran qué capas hay disponibles en el host y qué fuentes habilitan.

---

## Desinstalación: paquete vs. entorno

Cada paquete instalado se registra con su **entorno** (`native:<host>`, `wsl:<distro>`, `container:wrench-<fuente>-stable`, `wine:<prefijo>`, `proton:<prefijo>`, `wsm:library`, `wsml:runtime`, `lsm:runtime`, `darling:runtime`). Los paquetes que comparten un mismo entorno (p. ej. varios casks instalados con WSM, o paquetes en el mismo contenedor) forman un **entorno de paquetes**.

Al desinstalar un paquete que pertenece a un entorno con más paquetes:

1. **Modo interactivo (TTY)**: Wrench lista los paquetes y pregunta:
   ```
     1) Solo el paquete <nombre> (conserva el entorno y sus dependencias)
     2) Todo el entorno de paquetes '<id>' (paquete + dependencias instaladas)
   Elige [1 = solo paquete, 2 = todo el entorno] (por defecto 1):
   ```
2. **Sin TTY o con `--json`**: por defecto se elimina **solo el paquete**; usa `--environment` para el entorno completo o `--package-only` de forma explícita.
3. Antes de confirmar, Wrench muestra qué otros paquetes **dependen** del paquete o comparten su entorno, indicando el motivo (`comparte-entorno` o `dependencia-explicita`).
4. Al eliminar **todo el entorno** con dependientes, se exige `--force` en modo no interactivo (o confirmación explícita `[s/N]` en TTY). Con `--force` se eliminan también los dependientes explícitos que vivan en otros entornos y los entornos que queden vacíos.
5. El **entorno físico** (prefijo Wine/Proton, contenedor, biblioteca WSM, etc.) y las **dependencias del host** (p. ej. Wine instalado por Wrench) solo se limpian cuando el entorno queda vacío; si quedan paquetes, se conserva y se indica con una nota.

Opciones de `remove` / `pkg remove`:

| Flag | Efecto |
|---|---|
| `--package-only` | Elimina solo el paquete indicado y conserva el entorno compartido |
| `--environment` | Elimina el paquete y todo el entorno de paquetes/dependencias creado por Wrench |
| `--force` | Permite eliminar dependientes al usar `--environment` sin confirmación interactiva |
| `--dry-run` | Muestra el plan sin ejecutar ni modificar el estado |
| `--json` | Salida JSON (incluye `mode`, `dependents`, `removedPackages`, `cleanup`, `notes`, …) |

Las recetas instaladas también se pueden desinstalar (`wrench remove nostalgia`): se eliminan solo los directorios creados por Wrench, nunca directorios padre ajenos.

---

## Variables de entorno

| Variable | Uso |
|---|---|
| `WRENCH_STATE_FILE` | Ruta alternativa del estado (`state.json`) |
| `WRENCH_REGISTRY_DIR` | Directorio de registry alternativo al embebido |
| `WRENCH_DATA_DIR` | Raíz de datos (estado, prefijos Wine/Proton). Por defecto datos del sistema / `wrench` |
| `WRENCH_CACHE_DIR` | Raíz de caché (descargas, Chocolatey). Por defecto caché del sistema / `wrench` |
| `WRENCH_WSL_DISTRO` | Fuerza la distro WSL usada por el backend WSL |
| `WRENCH_CONTAINER_RUNTIME` | Fuerza el runtime de contenedores (`docker` o `podman`) |
| `WRENCH_WINE_BIN` / `WRENCH_WINEBOOT_BIN` | Binarios de Wine/wineboot |
| `WRENCH_PROTON_BIN` | Binario de Proton o `umu-run` |
| `WRENCH_WSM_BIN` / `WRENCH_WSM_CMD` | Binario o plantilla de comando de WSM (`mxhm11cr/WSM`) |
| `WRENCH_WSML_BIN` / `WRENCH_LSM_BIN` / `WRENCH_DARLING_BIN` | Binarios de WSML, LSM y Darling |
| `WRENCH_SUDO` | Comando de elevación (por defecto `sudo`, `doas` o `pkexec`) |
| `WINEPREFIX` / `STEAM_COMPAT_DATA_PATH` | Prefijos Wine/Proton personalizados |

El estado se guarda en `WRENCH_STATE_FILE` o en `<raíz de datos>/state.json` e incluye `packages`, `environments` y `recipes`.

---

## Seguridad

- Los comandos se ejecutan exclusivamente mediante listas de argumentos (`Command::new` + argumentos), sin `eval()` ni interpolación en un shell.
- Los artefactos de Chocolatey se descargan por HTTPS y se extraen con validación de rutas; no se ejecuta nada fuera del backend seleccionado.
- Las recetas se validan contra [`registry/schema.json`](./registry/schema.json) y las recetas embebidas se auditan en cada `doctor`.
- Solo se aceptan canales estables; las versiones prerelease se filtran tanto al buscar como al instalar.
- Los instaladores verifican el checksum SHA-256 del binario descargado antes de instalarlo.

---

## Desarrollo y pruebas

Requisitos: Rust estable (`rustup`). En Linux, `pkg-config` y `libssl-dev` para `native-tls`.

```bash
cargo test            # pruebas de registry, recetas, canales estables, backends y desinstalación
cargo build --release
cargo run -- doctor
cargo run -- install nostalgia --stack react --dry-run --json
```

Las pruebas incluyen:

- validación del schema y de las 5 recetas auditadas (ramas `master` de OpenMAX, `main` de `oc-1-studio`, `php-pdo_sqlite` de `mini-cloud`);
- planes `react` vs. `vanilla` sin efectos laterales;
- `doctor` y aislamiento de versión (no empieza por `3.`);
- filtros de canal estable en APT, pacman, Homebrew y Chocolatey;
- matriz de backends (`WSM`, `WSML`, `LSM`, `Darling`, Wine/Proton, WSL, contenedores);
- desinstalación por paquete vs. entorno, dependientes, `--force`, `--dry-run` y recetas.

El flujo de CI ([`.github/workflows/ci.yml`](./.github/workflows/ci.yml)) ejecuta pruebas y compilación release en Ubuntu, macOS y Windows. Al publicar un tag `v*`, [`.github/workflows/release.yml`](./.github/workflows/release.yml) compila y publica los binarios:

- `wrench-linux-x86_64.tar.gz`
- `wrench-macos-x86_64.tar.gz`
- `wrench-macos-aarch64.tar.gz`
- `wrench-windows-x86_64.zip`
- `SHA256SUMS`

---

## Licencia

MIT — Lott-Campuzano.
