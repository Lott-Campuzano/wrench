use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::util::{find_in_path, which};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostOs {
    Windows,
    Linux,
    MacOs,
}

impl HostOs {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            HostOs::Windows
        } else if cfg!(target_os = "macos") {
            HostOs::MacOs
        } else {
            HostOs::Linux
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            HostOs::Windows => "windows",
            HostOs::Linux => "linux",
            HostOs::MacOs => "macos",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            HostOs::Windows => "Windows",
            HostOs::Linux => "Linux",
            HostOs::MacOs => "macOS",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinuxFamily {
    Debian,
    Arch,
    Other,
    NotLinux,
}

impl LinuxFamily {
    pub fn as_str(&self) -> &'static str {
        match self {
            LinuxFamily::Debian => "debian",
            LinuxFamily::Arch => "arch",
            LinuxFamily::Other => "other",
            LinuxFamily::NotLinux => "not-linux",
        }
    }
}

/// Detecta la familia de la distribución Linux actual leyendo /etc/os-release
/// y, como respaldo, la presencia de apt-get / pacman.
pub fn linux_family() -> LinuxFamily {
    if !cfg!(target_os = "linux") {
        return LinuxFamily::NotLinux;
    }
    let mut tokens: Vec<String> = Vec::new();
    if let Ok(content) = std::fs::read_to_string("/etc/os-release") {
        for line in content.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim().trim_matches('"').trim_matches('\'').to_ascii_lowercase();
            if key == "ID" || key == "ID_LIKE" || key == "NAME" {
                for tok in value.split_whitespace() {
                    tokens.push(tok.to_string());
                }
                tokens.push(value);
            }
        }
    }
    for t in &tokens {
        if t.contains("arch") || t.contains("manjaro") || t.contains("omarchy") || t.contains("endeavour") {
            return LinuxFamily::Arch;
        }
    }
    for t in &tokens {
        if t.contains("debian") || t.contains("ubuntu") || t.contains("mint") || t.contains("pop") {
            return LinuxFamily::Debian;
        }
    }
    if find_in_path(&["apt-get"]).is_some() && find_in_path(&["apt-cache"]).is_some() {
        return LinuxFamily::Debian;
    }
    if find_in_path(&["pacman"]).is_some() {
        return LinuxFamily::Arch;
    }
    LinuxFamily::Other
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub os: HostOs,
    pub os_name: String,
    pub arch: String,
    pub linux_family: LinuxFamily,
    pub exe: Option<String>,
}

pub fn host_info() -> HostInfo {
    HostInfo {
        os: HostOs::current(),
        os_name: HostOs::current().display_name().to_string(),
        arch: std::env::consts::ARCH.to_string(),
        linux_family: linux_family(),
        exe: std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string()),
    }
}

/// Devuelve el directorio del usuario actual (HOME / USERPROFILE).
pub fn home_dir() -> PathBuf {
    crate::paths::home_dir()
}

/// Programa de Python detectado para usar en pasos de receta.
pub fn resolve_python_program() -> Option<String> {
    for (prog, args) in [
        ("python3", vec!["--version"]),
        ("python", vec!["--version"]),
        ("py", vec!["-3", "--version"]),
    ] {
        if which(&[prog]).is_none() {
            continue;
        }
        let arg_refs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        if crate::util::run_capture(prog, &arg_refs).is_some() {
            return Some(prog.to_string());
        }
    }
    None
}
