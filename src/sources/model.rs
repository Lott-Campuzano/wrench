use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceId {
    Apt,
    Pacman,
    Brew,
    Choco,
}

impl SourceId {
    pub const ALL: [SourceId; 4] = [SourceId::Apt, SourceId::Pacman, SourceId::Brew, SourceId::Choco];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "apt" | "apt-get" | "deb" | "debian" | "ubuntu" => Some(SourceId::Apt),
            "pacman" | "arch" | "archlinux" => Some(SourceId::Pacman),
            "brew" | "homebrew" => Some(SourceId::Brew),
            "choco" | "chocolatey" => Some(SourceId::Choco),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            SourceId::Apt => "apt",
            SourceId::Pacman => "pacman",
            SourceId::Brew => "brew",
            SourceId::Choco => "choco",
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            SourceId::Apt => "APT · Debian/Ubuntu (stable)",
            SourceId::Pacman => "pacman · Arch Linux (stable)",
            SourceId::Brew => "Homebrew · macOS/Linuxbrew (stable)",
            SourceId::Choco => "Chocolatey · Windows (stable)",
        }
    }

    pub fn origin_os(&self) -> OriginOs {
        match self {
            SourceId::Apt => OriginOs::LinuxDebian,
            SourceId::Pacman => OriginOs::LinuxArch,
            SourceId::Brew => OriginOs::MacOs,
            SourceId::Choco => OriginOs::Windows,
        }
    }

    /// Gestor nativo del que depende cada fuente.
    pub fn native_manager(&self) -> &'static str {
        match self {
            SourceId::Apt => "apt-get",
            SourceId::Pacman => "pacman",
            SourceId::Brew => "brew",
            SourceId::Choco => "choco",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OriginOs {
    LinuxDebian,
    LinuxArch,
    MacOs,
    Windows,
}

impl OriginOs {
    pub fn as_str(&self) -> &'static str {
        match self {
            OriginOs::LinuxDebian => "linux-debian",
            OriginOs::LinuxArch => "linux-arch",
            OriginOs::MacOs => "macos",
            OriginOs::Windows => "windows",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            OriginOs::LinuxDebian => "Linux (Debian/Ubuntu)",
            OriginOs::LinuxArch => "Linux (Arch)",
            OriginOs::MacOs => "macOS",
            OriginOs::Windows => "Windows",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrewKind {
    Formula,
    Cask,
}

impl BrewKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "formula" | "formulae" | "formulas" => Some(BrewKind::Formula),
            "cask" | "casks" => Some(BrewKind::Cask),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            BrewKind::Formula => "formula",
            BrewKind::Cask => "cask",
        }
    }
}

/// Formato lógico normalizado de un paquete entre ecosistemas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackageFormat {
    /// Paquete del sistema nativo de una distro (deb, pkg.tar.zst, nupkg nativo).
    System,
    Formula,
    Cask,
}

impl PackageFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            PackageFormat::System => "system",
            PackageFormat::Formula => "formula",
            PackageFormat::Cask => "cask",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "system" | "native" => Some(PackageFormat::System),
            "formula" => Some(PackageFormat::Formula),
            "cask" => Some(PackageFormat::Cask),
            _ => None,
        }
    }

    pub fn brew_kind(&self) -> Option<BrewKind> {
        match self {
            PackageFormat::Formula => Some(BrewKind::Formula),
            PackageFormat::Cask => Some(BrewKind::Cask),
            PackageFormat::System => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageInfo {
    pub source: SourceId,
    pub name: String,
    pub version: String,
    pub description: String,
    pub channel: String,
    pub origin: OriginOs,
    pub format: PackageFormat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
}

impl PackageInfo {
    pub fn channel_label(&self) -> &'static str {
        "stable"
    }
}

/// Heurística para detectar versiones preliminares (alpha/beta/rc/dev...).
pub fn version_looks_prerelease(version: &str) -> bool {
    let lower = version.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    const MARKERS: &[&str] = &[
        "alpha", "beta", "rc", "pre", "preview", "dev", "devel", "nightly", "snapshot",
        "canary", "insiders", "unstable", "testing", "experimental", "next",
    ];
    for t in &tokens {
        if MARKERS.contains(t) {
            return true;
        }
        for m in MARKERS {
            if let Some(pos) = t.find(m) {
                let before = &t[..pos];
                let after = &t[pos + m.len()..];
                // El marcador debe ir al inicio, tras un prefijo `v` o tras
                // dígitos de versión, y seguido solo de dígitos (p. ej. `2.0rc1`,
                // `beta2`, `v1preview3`); así evitamos falsos positivos como
                // `arch` o `sources`.
                let before_ok = before.is_empty()
                    || before.chars().all(|c| c.is_ascii_digit())
                    || before
                        .strip_prefix('v')
                        .map(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit()))
                        .unwrap_or(false);
                let after_ok = after.chars().all(|c| c.is_ascii_digit());
                if before_ok && after_ok {
                    return true;
                }
            }
        }
    }
    false
}
