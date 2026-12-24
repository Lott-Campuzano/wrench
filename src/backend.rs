use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Result, WrenchError};
use crate::paths::{default_proton_prefix, default_wine_prefix, home_dir};
use crate::platform::{host_info, linux_family, HostOs, LinuxFamily};
use crate::sources::model::{BrewKind, PackageFormat, SourceId};
use crate::sources::{apt, brew, choco, pacman};
use crate::util::{decode_windows_text, find_in_path, run_capture, run_capture_bytes, which};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    Native,
    Wine,
    Proton,
    Wsl,
    Container,
    Wsm,
    WsmLinux,
    Lsm,
    Darling,
}

impl Backend {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "native" | "nativo" => Some(Backend::Native),
            "wine" => Some(Backend::Wine),
            "proton" => Some(Backend::Proton),
            "wsl" => Some(Backend::Wsl),
            "container" | "contenedor" | "docker" | "podman" => Some(Backend::Container),
            "wsm" => Some(Backend::Wsm),
            "wsm-linux" | "wsml" => Some(Backend::WsmLinux),
            "lsm" => Some(Backend::Lsm),
            "darling" => Some(Backend::Darling),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Backend::Native => "native",
            Backend::Wine => "wine",
            Backend::Proton => "proton",
            Backend::Wsl => "wsl",
            Backend::Container => "container",
            Backend::Wsm => "wsm",
            Backend::WsmLinux => "wsm-linux",
            Backend::Lsm => "lsm",
            Backend::Darling => "darling",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Backend::Native => "Nativo del host",
            Backend::Wine => "Wine",
            Backend::Proton => "Proton / umu-launcher",
            Backend::Wsl => "WSL (Windows Subsystem for Linux)",
            Backend::Container => "Contenedor (Docker/Podman)",
            Backend::Wsm => "WSM (Windows Subsystem for macOS)",
            Backend::WsmLinux => "WSML (WSM-Linux)",
            Backend::Lsm => "LSM (Linux Subsystem for macOS)",
            Backend::Darling => "Darling",
        }
    }

    /// El backend puede ejecutarse en el SO anfitrión indicado.
    pub fn host_supported(&self, host: HostOs) -> bool {
        match self {
            Backend::Native | Backend::Container => true,
            Backend::Wsl | Backend::Wsm => host == HostOs::Windows,
            Backend::Wine | Backend::Proton | Backend::WsmLinux | Backend::Lsm | Backend::Darling => {
                host != HostOs::Windows
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedBackend {
    pub backend: Backend,
    pub env_id: String,
    pub env_label: String,
    pub detail: String,
    /// Directorio propio del entorno (prefijo Wine/Proton), si aplica.
    pub root: Option<PathBuf>,
    pub container: Option<String>,
    pub wsl_distro: Option<String>,
    /// Si Wrench puede eliminar el entorno al desinstalar todo el entorno.
    pub owned: bool,
}

impl ResolvedBackend {
    pub fn summary(&self) -> String {
        format!("{} [{}]", self.backend.as_str(), self.env_label)
    }
}

// ---------------------------------------------------------------------------
// Detección de runtimes
// ---------------------------------------------------------------------------

pub fn wsl_available() -> bool {
    cfg!(windows) && which(&["wsl.exe", "wsl"]).is_some()
}

pub fn wsl_exe() -> String {
    which(&["wsl.exe", "wsl"]).unwrap_or_else(|| "wsl.exe".to_string())
}

/// Lista de distribuciones WSL instaladas (decodifica UTF-16LE de `wsl -l -q`).
pub fn wsl_distros() -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let exe = wsl_exe();
    let args = vec!["-l".to_string(), "-q".to_string()];
    let Some(bytes) = run_capture_bytes(&exe, &args) else {
        return Vec::new();
    };
    let text = decode_windows_text(&bytes);
    text.lines()
        .map(|l| l.trim().trim_matches('\0').trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("Windows"))
        .collect()
}

fn wsl_probe(distro: &str, script: &str) -> bool {
    let exe = wsl_exe();
    let args: Vec<String> = vec![
        "-d".into(),
        distro.to_string(),
        "--exec".into(),
        "sh".into(),
        "-lc".into(),
        script.to_string(),
    ];
    run_capture(&exe, &args).is_some()
}

pub fn wsl_distro_for(source: SourceId) -> Option<String> {
    if !wsl_available() {
        return None;
    }
    let script = match source {
        SourceId::Apt => "command -v apt-get >/dev/null 2>&1 && command -v apt-cache >/dev/null 2>&1",
        SourceId::Pacman => "command -v pacman >/dev/null 2>&1",
        SourceId::Brew => "command -v brew >/dev/null 2>&1",
        SourceId::Choco => return None,
    };
    let override_distro = std::env::var("WRENCH_WSL_DISTRO")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(d) = override_distro {
        if wsl_distros().iter().any(|x| x.eq_ignore_ascii_case(&d)) && wsl_probe(&d, script) {
            return Some(d);
        }
        return None;
    }
    let distros = wsl_distros();
    for d in distros {
        if wsl_probe(&d, script) {
            return Some(d);
        }
    }
    None
}

pub fn container_runtime() -> Option<String> {
    if let Ok(rt) = std::env::var("WRENCH_CONTAINER_RUNTIME") {
        let rt = rt.trim();
        if !rt.is_empty() {
            return which(&[rt]).or_else(|| Some(rt.to_string()));
        }
    }
    which(&["docker", "podman"])
}

pub fn container_name(source: SourceId) -> String {
    format!("wrench-{}-stable", source.as_str())
}

pub fn container_image(source: SourceId) -> &'static str {
    match source {
        SourceId::Apt => "debian:stable-slim",
        SourceId::Pacman => "archlinux:latest",
        SourceId::Brew | SourceId::Choco => "debian:stable-slim",
    }
}

pub fn wine_bin() -> Option<String> {
    if let Ok(bin) = std::env::var("WRENCH_WINE_BIN") {
        let bin = bin.trim();
        if !bin.is_empty() {
            return Some(bin.to_string());
        }
    }
    if cfg!(windows) {
        return None;
    }
    which(&["wine", "wine64"])
}

pub fn wineboot_bin(wine: &str) -> Option<String> {
    if let Ok(bin) = std::env::var("WRENCH_WINEBOOT_BIN") {
        let bin = bin.trim();
        if !bin.is_empty() {
            return Some(bin.to_string());
        }
    }
    if let Some(w) = which(&["wineboot", "wineboot.exe"]) {
        return Some(w);
    }
    let parent = std::path::Path::new(wine).parent()?;
    crate::util::dir_contains(parent, &["wineboot", "wineboot.exe"])
        .map(|p| p.to_string_lossy().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtonKind {
    Proton,
    Umu,
}

#[derive(Debug, Clone)]
pub struct ProtonInfo {
    pub bin: String,
    pub kind: ProtonKind,
}

fn proton_candidates() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let home = home_dir();
    for base in [
        home.join(".steam").join("steam").join("steamapps").join("common"),
        home.join(".local").join("share").join("Steam").join("steamapps").join("common"),
        home.join(".steam").join("root").join("steamapps").join("common"),
    ] {
        dirs.push(base);
    }
    for tool_dir in [
        home.join(".steam").join("root").join("compatibilitytools.d"),
        home.join(".local").join("share").join("Steam").join("compatibilitytools.d"),
    ] {
        if let Ok(rd) = std::fs::read_dir(&tool_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    dirs.push(p);
                }
            }
        }
    }
    dirs
}

fn find_proton_in(dirs: &[PathBuf]) -> Option<String> {
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if name.contains("proton") {
                let candidate = p.join("proton");
                if candidate.is_file() {
                    found.push(candidate);
                }
            }
        }
    }
    found.sort();
    found.last().map(|p| p.to_string_lossy().to_string())
}

pub fn proton_info() -> Option<ProtonInfo> {
    if let Ok(bin) = std::env::var("WRENCH_PROTON_BIN") {
        let bin = bin.trim();
        if !bin.is_empty() {
            let kind = if bin.to_ascii_lowercase().contains("umu") {
                ProtonKind::Umu
            } else {
                ProtonKind::Proton
            };
            return Some(ProtonInfo {
                bin: bin.to_string(),
                kind,
            });
        }
    }
    if cfg!(windows) {
        return None;
    }
    if let Some(umu) = which(&["umu-run"]) {
        return Some(ProtonInfo {
            bin: umu,
            kind: ProtonKind::Umu,
        });
    }
    if let Some(proton) = find_proton_in(&proton_candidates()) {
        return Some(ProtonInfo {
            bin: proton,
            kind: ProtonKind::Proton,
        });
    }
    which(&["proton"]).map(|p| ProtonInfo {
        bin: p,
        kind: ProtonKind::Proton,
    })
}

pub fn wsm_bin() -> Option<String> {
    if let Ok(bin) = std::env::var("WRENCH_WSM_BIN") {
        let bin = bin.trim();
        if !bin.is_empty() {
            return Some(bin.to_string());
        }
    }
    if !cfg!(windows) {
        return None;
    }
    if let Some(found) = which(&["wsm.exe", "wsm", "wsm-manager.exe"]) {
        return Some(found);
    }
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let base = PathBuf::from(local).join("Programs").join("WSM");
    crate::util::dir_contains(&base, &["wsm.exe", "WSM.exe", "wsm-manager.exe", "WSM Manager.exe"])
        .map(|p| p.to_string_lossy().to_string())
}

pub fn wsm_cmd_template() -> Option<String> {
    std::env::var("WRENCH_WSM_CMD")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Ruta de un ejecutable auxiliar en `~/.local/bin` o PATH.
fn local_or_path(env_key: &str, home_rel: &str, names: &[&str]) -> Option<String> {
    if let Ok(bin) = std::env::var(env_key) {
        let bin = bin.trim();
        if !bin.is_empty() {
            return Some(bin.to_string());
        }
    }
    if cfg!(windows) {
        return None;
    }
    if let Some(found) = which(names) {
        return Some(found);
    }
    let home_candidate = home_dir().join(home_rel);
    if home_candidate.is_file() {
        return Some(home_candidate.to_string_lossy().to_string());
    }
    None
}

pub fn wsml_bin() -> Option<String> {
    local_or_path(
        "WRENCH_WSML_BIN",
        ".local/bin/wsml",
        &["wsml", "WSML-x86_64.AppImage", "wsml.AppImage"],
    )
}

pub fn lsm_bin() -> Option<String> {
    local_or_path("WRENCH_LSM_BIN", ".local/bin/lsm", &["lsm"])
}

pub fn darling_bin() -> Option<String> {
    local_or_path("WRENCH_DARLING_BIN", ".local/bin/darling", &["darling"])
}

// ---------------------------------------------------------------------------
// Matriz de resolución
// ---------------------------------------------------------------------------

pub fn native_available(source: SourceId, format: PackageFormat) -> bool {
    let host = HostOs::current();
    match source {
        SourceId::Apt => host == HostOs::Linux && apt::available_native(),
        SourceId::Pacman => host == HostOs::Linux && pacman::available_native(),
        SourceId::Brew => {
            if host == HostOs::Linux && linux_family() != LinuxFamily::Debian {
                brew::available_native()
            } else if host == HostOs::MacOs {
                if format == PackageFormat::Cask {
                    brew::available_native()
                } else {
                    brew::available_native()
                }
            } else {
                cfg!(target_os = "linux") && brew::available_native()
            }
        }
        SourceId::Choco => host == HostOs::Windows && choco::available_native(),
    }
}

fn native_hint(source: SourceId, format: PackageFormat) -> String {
    match (source, HostOs::current()) {
        (SourceId::Apt, HostOs::Windows) => {
            "APT no es nativo en Windows: instala una distro WSL (p. ej. `wsl --install -d Debian`) o Docker/Podman".into()
        }
        (SourceId::Apt, HostOs::MacOs) => {
            "APT no es nativo en macOS: instala Docker/Podman (contenedor Debian estable)".into()
        }
        (SourceId::Apt, HostOs::Linux) => {
            "APT requiere una distro Linux de la familia Debian/Ubuntu con apt-get y apt-cache".into()
        }
        (SourceId::Pacman, HostOs::Windows) => {
            "pacman no es nativo en Windows: instala una distro WSL basada en Arch o Docker/Podman".into()
        }
        (SourceId::Pacman, HostOs::MacOs) => {
            "pacman no es nativo en macOS: instala Docker/Podman (contenedor Arch Linux)".into()
        }
        (SourceId::Pacman, HostOs::Linux) => {
            "pacman requiere un host Arch Linux (o un contenedor Arch estable)".into()
        }
        (SourceId::Brew, _) if format == PackageFormat::Cask => {
            "Los casks de Homebrew requieren macOS con brew, o una capa macOS: WSM (Windows), WSML/LSM/Darling (Linux)".into()
        }
        (SourceId::Brew, HostOs::Windows) => {
            "Las fórmulas de Homebrew en Windows requieren Linuxbrew dentro de WSL".into()
        }
        (SourceId::Brew, _) => {
            "Homebrew no está instalado. Instálalo desde https://brew.sh/ (Linuxbrew en Linux/WSL)".into()
        }
        (SourceId::Choco, _) => {
            "Chocolatey no está instalado. Instálalo en Windows o usa backend Wine/Proton en Linux/macOS".into()
        }
    }
}

fn native_resolution(source: SourceId) -> ResolvedBackend {
    ResolvedBackend {
        backend: Backend::Native,
        env_id: format!("native:{}", source.as_str()),
        env_label: "sistema nativo".to_string(),
        detail: format!("gestor nativo {}", source.native_manager()),
        root: None,
        container: None,
        wsl_distro: None,
        owned: false,
    }
}

fn wsl_resolution(distro: &str) -> ResolvedBackend {
    ResolvedBackend {
        backend: Backend::Wsl,
        env_id: format!("wsl:{distro}"),
        env_label: format!("WSL · {distro}"),
        detail: format!("ejecutando dentro de la distro WSL '{distro}'"),
        root: None,
        container: None,
        wsl_distro: Some(distro.to_string()),
        owned: false,
    }
}

fn container_resolution(source: SourceId, runtime: &str) -> ResolvedBackend {
    let name = container_name(source);
    ResolvedBackend {
        backend: Backend::Container,
        env_id: format!("container:{name}"),
        env_label: format!("contenedor '{name}'"),
        detail: format!("{runtime} · imagen {}", container_image(source)),
        root: None,
        container: Some(name),
        wsl_distro: None,
        owned: true,
    }
}

fn wine_resolution() -> ResolvedBackend {
    let prefix = default_wine_prefix();
    let user_prefix = std::env::var("WINEPREFIX")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    ResolvedBackend {
        backend: Backend::Wine,
        env_id: format!("wine:{}", prefix.display()),
        env_label: "prefijo Wine".to_string(),
        detail: format!("prefijo {}", prefix.display()),
        root: Some(prefix),
        container: None,
        wsl_distro: None,
        owned: !user_prefix,
    }
}

fn proton_resolution(info: &ProtonInfo) -> ResolvedBackend {
    let prefix = default_proton_prefix();
    let user_prefix = std::env::var("STEAM_COMPAT_DATA_PATH")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    ResolvedBackend {
        backend: Backend::Proton,
        env_id: format!("proton:{}", prefix.display()),
        env_label: "prefijo Proton".to_string(),
        detail: format!("{} ({:?})", info.bin, info.kind),
        root: Some(prefix),
        container: None,
        wsl_distro: None,
        owned: !user_prefix,
    }
}

fn wsm_resolution() -> ResolvedBackend {
    ResolvedBackend {
        backend: Backend::Wsm,
        env_id: "wsm:library".to_string(),
        env_label: "biblioteca WSM".to_string(),
        detail: "WSM (Windows Subsystem for macOS)".to_string(),
        root: None,
        container: None,
        wsl_distro: None,
        owned: false,
    }
}

fn mac_layer_resolution(backend: Backend) -> ResolvedBackend {
    match backend {
        Backend::WsmLinux => ResolvedBackend {
            backend,
            env_id: "wsml:runtime".to_string(),
            env_label: "runtime WSML".to_string(),
            detail: "WSML (WSM-Linux) abre .dmg/.pkg/.zip en macOS virtualizado".to_string(),
            root: None,
            container: None,
            wsl_distro: None,
            owned: false,
        },
        Backend::Lsm => ResolvedBackend {
            backend,
            env_id: "lsm:runtime".to_string(),
            env_label: "runtime LSM".to_string(),
            detail: "LSM instala .dmg/.pkg/.zip en macOS virtualizado".to_string(),
            root: None,
            container: None,
            wsl_distro: None,
            owned: false,
        },
        _ => ResolvedBackend {
            backend: Backend::Darling,
            env_id: "darling:runtime".to_string(),
            env_label: "prefijo Darling".to_string(),
            detail: "Darling (traducción de binarios macOS a Linux)".to_string(),
            root: None,
            container: None,
            wsl_distro: None,
            owned: false,
        },
    }
}

fn resolve_explicit(
    backend: Backend,
    source: SourceId,
    format: PackageFormat,
) -> Result<ResolvedBackend> {
    let host = HostOs::current();
    if !backend.host_supported(host) {
        return Err(WrenchError::unsupported(format!(
            "El backend '{}' no puede ejecutarse en {}.",
            backend.as_str(),
            host.display_name()
        )));
    }
    match backend {
        Backend::Native => {
            if !native_available(source, format) {
                return Err(WrenchError::unsupported(format!(
                    "Backend nativo no disponible para {} en {}: {}",
                    source.as_str(),
                    host.display_name(),
                    native_hint(source, format)
                )));
            }
            Ok(native_resolution(source))
        }
        Backend::Wine => {
            if source != SourceId::Choco || format != PackageFormat::System {
                return Err(WrenchError::unsupported(
                    "El backend Wine solo aplica a paquetes de Chocolatey (.nupkg con instaladores Windows)",
                ));
            }
            Ok(wine_resolution())
        }
        Backend::Proton => {
            if source != SourceId::Choco || format != PackageFormat::System {
                return Err(WrenchError::unsupported(
                    "El backend Proton solo aplica a paquetes de Chocolatey",
                ));
            }
            let info = proton_info().ok_or_else(|| {
                WrenchError::unsupported(
                    "No se encontró Proton ni umu-run. Instala Proton (Steam) o umu-launcher, o define WRENCH_PROTON_BIN.",
                )
            })?;
            Ok(proton_resolution(&info))
        }
        Backend::Wsl => {
            if !cfg!(windows) {
                return Err(WrenchError::unsupported(
                    "El backend WSL solo está disponible en Windows",
                ));
            }
            if !wsl_available() {
                return Err(WrenchError::unsupported(
                    "WSL no está instalado. Ejecuta `wsl --install -d Debian` o `wsl --install -d ArchLinux`.",
                ));
            }
            match source {
                SourceId::Apt | SourceId::Pacman | SourceId::Brew => {
                    let distro = wsl_distro_for(source).ok_or_else(|| {
                        WrenchError::unsupported(format!(
                            "Ninguna distro WSL tiene {}. Para APT usa Debian/Ubuntu; para pacman usa una distro Arch; para fórmulas brew instala Linuxbrew dentro de WSL.",
                            match source {
                                SourceId::Apt => "apt-get/apt-cache",
                                SourceId::Pacman => "pacman",
                                _ => "brew",
                            }
                        ))
                    })?;
                    Ok(wsl_resolution(&distro))
                }
                SourceId::Choco => Err(WrenchError::unsupported(
                    "WSL no aplica a paquetes de Chocolatey; usa Wine/Proton o el backend nativo de Windows",
                )),
            }
        }
        Backend::Container => {
            if !matches!(source, SourceId::Apt | SourceId::Pacman) {
                return Err(WrenchError::unsupported(
                    "El backend de contenedor solo aplica a paquetes APT o pacman",
                ));
            }
            let runtime = container_runtime().ok_or_else(|| {
                WrenchError::unsupported(
                    "No se encontró Docker ni Podman. Instala uno (o define WRENCH_CONTAINER_RUNTIME).",
                )
            })?;
            Ok(container_resolution(source, &runtime))
        }
        Backend::Wsm => {
            if source != SourceId::Brew || format != PackageFormat::Cask {
                return Err(WrenchError::unsupported(
                    "WSM solo se usa para casks de Homebrew (apps de macOS) en Windows",
                ));
            }
            if !cfg!(windows) {
                return Err(WrenchError::unsupported(
                    "WSM solo está disponible en Windows",
                ));
            }
            if wsm_bin().is_none() && wsm_cmd_template().is_none() {
                return Err(WrenchError::unsupported(
                    "WSM no está instalado. Descárgalo desde https://github.com/mxhm11cr/WSM/releases (o define WRENCH_WSM_BIN).",
                ));
            }
            Ok(wsm_resolution())
        }
        Backend::WsmLinux => {
            if source != SourceId::Brew || format != PackageFormat::Cask {
                return Err(WrenchError::unsupported(
                    "WSML solo se usa para casks de Homebrew en Linux",
                ));
            }
            if wsml_bin().is_none() {
                return Err(WrenchError::unsupported(
                    "WSML no está instalado. Instala WSML (https://github.com/akitaonrails/WSM-Linux) o define WRENCH_WSML_BIN.",
                ));
            }
            Ok(mac_layer_resolution(Backend::WsmLinux))
        }
        Backend::Lsm => {
            if source != SourceId::Brew || format != PackageFormat::Cask {
                return Err(WrenchError::unsupported(
                    "LSM solo se usa para casks de Homebrew en Linux",
                ));
            }
            if lsm_bin().is_none() {
                return Err(WrenchError::unsupported(
                    "LSM no está instalado. Instálalo desde https://github.com/janoschbl/LSM o define WRENCH_LSM_BIN.",
                ));
            }
            Ok(mac_layer_resolution(Backend::Lsm))
        }
        Backend::Darling => {
            if source != SourceId::Brew || format != PackageFormat::Cask {
                return Err(WrenchError::unsupported(
                    "Darling solo se usa para artefactos macOS de casks de Homebrew",
                ));
            }
            if darling_bin().is_none() {
                return Err(WrenchError::unsupported(
                    "Darling no está instalado. Instálalo desde https://github.com/darlinghq/darling o define WRENCH_DARLING_BIN.",
                ));
            }
            Ok(mac_layer_resolution(Backend::Darling))
        }
    }
}

/// Resuelve el backend óptimo para una fuente/formato en el host actual.
/// `requested`: `None` o "auto" para automático.
pub fn resolve(
    source: SourceId,
    format: PackageFormat,
    requested: Option<&str>,
) -> Result<ResolvedBackend> {
    let req = requested.unwrap_or("auto").trim().to_ascii_lowercase();
    if !req.is_empty() && req != "auto" {
        let backend = Backend::parse(&req).ok_or_else(|| {
            WrenchError::msg(format!(
                "Backend desconocido: '{req}'. Válidos: auto, native, wine, proton, wsl, container, wsm, wsm-linux, lsm, darling"
            ))
        })?;
        return resolve_explicit(backend, source, format);
    }

    let host = HostOs::current();
    match source {
        SourceId::Apt => {
            if host == HostOs::Linux && native_available(SourceId::Apt, format) {
                return Ok(native_resolution(SourceId::Apt));
            }
            if host == HostOs::Windows {
                if let Some(distro) = wsl_distro_for(SourceId::Apt) {
                    return Ok(wsl_resolution(&distro));
                }
            }
            if let Some(rt) = container_runtime() {
                return Ok(container_resolution(SourceId::Apt, &rt));
            }
            if host == HostOs::Windows && !wsl_available() {
                return Err(WrenchError::unsupported(format!(
                    "No hay backend para APT en Windows: {}. O instala Docker/Podman.",
                    native_hint(SourceId::Apt, format)
                )));
            }
            Err(WrenchError::unsupported(format!(
                "No hay backend disponible para APT en {}: {}",
                host.display_name(),
                if host == HostOs::Windows && wsl_available() {
                    "ninguna distro WSL tiene apt, y no se encontró Docker/Podman".to_string()
                } else {
                    native_hint(SourceId::Apt, format)
                }
            )))
        }
        SourceId::Pacman => {
            if host == HostOs::Linux && native_available(SourceId::Pacman, format) {
                return Ok(native_resolution(SourceId::Pacman));
            }
            if host == HostOs::Windows {
                if let Some(distro) = wsl_distro_for(SourceId::Pacman) {
                    return Ok(wsl_resolution(&distro));
                }
            }
            if let Some(rt) = container_runtime() {
                return Ok(container_resolution(SourceId::Pacman, &rt));
            }
            Err(WrenchError::unsupported(format!(
                "No hay backend disponible para pacman en {}: {}",
                host.display_name(),
                native_hint(SourceId::Pacman, format)
            )))
        }
        SourceId::Brew => match format {
            PackageFormat::Cask => match host {
                HostOs::MacOs => {
                    if native_available(SourceId::Brew, format) {
                        Ok(native_resolution(SourceId::Brew))
                    } else {
                        Err(WrenchError::unsupported(native_hint(source_brew(), format)))
                    }
                }
                HostOs::Windows => {
                    if wsm_bin().is_some() || wsm_cmd_template().is_some() {
                        Ok(wsm_resolution())
                    } else {
                        Err(WrenchError::unsupported(
                            "No hay capa macOS en Windows. Instala WSM desde https://github.com/mxhm11cr/WSM/releases (o define WRENCH_WSM_BIN).",
                        ))
                    }
                }
                HostOs::Linux => {
                    if wsml_bin().is_some() {
                        Ok(mac_layer_resolution(Backend::WsmLinux))
                    } else if lsm_bin().is_some() {
                        Ok(mac_layer_resolution(Backend::Lsm))
                    } else if darling_bin().is_some() {
                        Ok(mac_layer_resolution(Backend::Darling))
                    } else {
                        Err(WrenchError::unsupported(
                            "No hay runtime macOS en Linux. Instala WSML (recomendado, https://github.com/akitaonrails/WSM-Linux), LSM o Darling.",
                        ))
                    }
                }
            },
            PackageFormat::Formula => match host {
                HostOs::MacOs => {
                    if native_available(SourceId::Brew, format) {
                        Ok(native_resolution(SourceId::Brew))
                    } else {
                        Err(WrenchError::unsupported(native_hint(SourceId::Brew, format)))
                    }
                }
                HostOs::Linux => {
                    if native_available(SourceId::Brew, format) {
                        Ok(native_resolution(SourceId::Brew))
                    } else {
                        Err(WrenchError::unsupported(native_hint(SourceId::Brew, format)))
                    }
                }
                HostOs::Windows => {
                    if let Some(distro) = wsl_distro_for(SourceId::Brew) {
                        Ok(wsl_resolution(&distro))
                    } else {
                        Err(WrenchError::unsupported(native_hint(SourceId::Brew, format)))
                    }
                }
            },
            PackageFormat::System => Err(WrenchError::unsupported(
                "Formato de paquete de Homebrew inválido (esperado formula o cask)",
            )),
        },
        SourceId::Choco => match host {
            HostOs::Windows => {
                if native_available(SourceId::Choco, format) {
                    Ok(native_resolution(SourceId::Choco))
                } else {
                    Err(WrenchError::unsupported(native_hint(SourceId::Choco, format)))
                }
            }
            HostOs::Linux => {
                // Wine primero si ya está; si falta pero hay gestor nativo, se aprovisiona.
                if wine_bin().is_some() || apt::available_native() || pacman::available_native() {
                    Ok(wine_resolution())
                } else if let Some(info) = proton_info() {
                    Ok(proton_resolution(&info))
                } else {
                    Err(WrenchError::unsupported(
                        "No hay Wine ni Proton en Linux. Instala Wine (p. ej. `apt-get install wine` o `pacman -S wine`) o define WRENCH_PROTON_BIN.",
                    ))
                }
            }
            HostOs::MacOs => {
                if wine_bin().is_some() || brew::available_native() {
                    Ok(wine_resolution())
                } else if let Some(info) = proton_info() {
                    Ok(proton_resolution(&info))
                } else {
                    Err(WrenchError::unsupported(
                        "No hay Wine en macOS. Instala Wine (p. ej. `brew install --cask wine-stable`) o define WRENCH_WINE_BIN.",
                    ))
                }
            }
        },
    }
}

fn source_brew() -> SourceId {
    SourceId::Brew
}

// ---------------------------------------------------------------------------
// Diagnóstico de runtimes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub detail: String,
    pub used_for: Vec<String>,
}

pub fn runtime_statuses() -> Vec<RuntimeStatus> {
    let host = HostOs::current();
    let mut out = Vec::new();
    out.push(RuntimeStatus {
        id: "host".into(),
        label: "Host".into(),
        available: true,
        detail: format!(
            "{} · {} · familia Linux: {}",
            host.display_name(),
            std::env::consts::ARCH,
            linux_family().as_str()
        ),
        used_for: vec!["matriz de resolución".into()],
    });
    out.push(RuntimeStatus {
        id: "apt".into(),
        label: "APT nativo".into(),
        available: host == HostOs::Linux && apt::available_native(),
        detail: which(&["apt-get"]).unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["apt".into()],
    });
    out.push(RuntimeStatus {
        id: "pacman".into(),
        label: "pacman nativo".into(),
        available: host == HostOs::Linux && pacman::available_native(),
        detail: which(&["pacman"]).unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["pacman".into()],
    });
    out.push(RuntimeStatus {
        id: "choco".into(),
        label: "Chocolatey nativo".into(),
        available: host == HostOs::Windows && choco::available_native(),
        detail: which(&["choco"]).unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["choco".into()],
    });
    out.push(RuntimeStatus {
        id: "brew".into(),
        label: "Homebrew nativo".into(),
        available: matches!(host, HostOs::MacOs | HostOs::Linux) && brew::available_native(),
        detail: which(&["brew"]).unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["brew formula".into(), "brew cask (solo macOS)".into()],
    });
    let distros = wsl_distros();
    out.push(RuntimeStatus {
        id: "wsl".into(),
        label: "WSL".into(),
        available: wsl_available(),
        detail: if wsl_available() {
            if distros.is_empty() {
                "wsl.exe presente, sin distros instaladas".into()
            } else {
                format!("distros: {}", distros.join(", "))
            }
        } else {
            "no disponible".into()
        },
        used_for: vec!["apt en Windows".into(), "pacman en Windows".into(), "brew formula en Windows".into()],
    });
    let rt = container_runtime();
    out.push(RuntimeStatus {
        id: "container".into(),
        label: "Contenedor".into(),
        available: rt.is_some(),
        detail: rt.clone().unwrap_or_else(|| "sin Docker/Podman".into()),
        used_for: vec!["apt fuera de Debian".into(), "pacman fuera de Arch".into()],
    });
    let wine = wine_bin();
    out.push(RuntimeStatus {
        id: "wine".into(),
        label: "Wine".into(),
        available: wine.is_some(),
        detail: wine
            .or_else(|| {
                if host == HostOs::Linux && (apt::available_native() || pacman::available_native()) {
                    Some("se instalará automáticamente al usarse (APT/pacman)".into())
                } else if host == HostOs::MacOs && brew::available_native() {
                    Some("se instalará automáticamente con Homebrew (wine-stable)".into())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["choco en Linux/macOS".into()],
    });
    let proton = proton_info();
    out.push(RuntimeStatus {
        id: "proton".into(),
        label: "Proton / umu".into(),
        available: proton.is_some(),
        detail: proton
            .map(|p| p.bin)
            .unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["choco en Linux/macOS".into()],
    });
    let wsm = wsm_bin();
    let wsm_cmd = wsm_cmd_template();
    out.push(RuntimeStatus {
        id: "wsm".into(),
        label: "WSM".into(),
        available: host == HostOs::Windows && (wsm.is_some() || wsm_cmd.is_some()),
        detail: wsm_cmd.or(wsm).unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["brew cask en Windows".into()],
    });
    let wsml = wsml_bin();
    out.push(RuntimeStatus {
        id: "wsm-linux".into(),
        label: "WSML (WSM-Linux)".into(),
        available: host == HostOs::Linux && wsml.is_some(),
        detail: wsml.unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["brew cask en Linux".into()],
    });
    let lsm = lsm_bin();
    out.push(RuntimeStatus {
        id: "lsm".into(),
        label: "LSM".into(),
        available: host == HostOs::Linux && lsm.is_some(),
        detail: lsm.unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["brew cask en Linux".into()],
    });
    let darling = darling_bin();
    out.push(RuntimeStatus {
        id: "darling".into(),
        label: "Darling".into(),
        available: host != HostOs::Windows && darling.is_some(),
        detail: darling.unwrap_or_else(|| "no disponible".into()),
        used_for: vec!["brew cask en Linux".into()],
    });
    out
}

/// Información compacta del host para doctor/listados.
pub fn host_summary() -> serde_json::Value {
    serde_json::to_value(host_info()).unwrap_or(serde_json::Value::Null)
}

#[allow(dead_code)]
pub fn brew_kind_label(kind: BrewKind) -> &'static str {
    kind.as_str()
}

#[allow(dead_code)]
pub fn _find_in_path_keep_alive(names: &[&str]) -> Option<PathBuf> {
    find_in_path(names)
}
