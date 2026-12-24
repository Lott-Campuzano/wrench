use std::collections::HashMap;

use crate::sources::SourceCommand;
use crate::sources::model::{BrewKind, PackageFormat, PackageInfo, SourceId};
use crate::util::which;

fn base_env(cmd: SourceCommand) -> SourceCommand {
    cmd.with_env("LC_ALL", "C")
        .with_env("LANG", "C")
}

pub fn base_env_public(cmd: SourceCommand) -> SourceCommand {
    base_env(cmd)
}

/// Devuelve true si el nombre de suite/componente parece de canal no estable.
fn token_is_unstable(token: &str) -> bool {
    let t = token.to_ascii_lowercase();
    let t = t.trim_end_matches('/');
    matches!(
        t,
        "unstable" | "experimental" | "sid" | "testing" | "alpha" | "beta" | "rc"
            | "preview" | "devel" | "nightly" | "proposed" | "backports"
    ) || t.contains("unstable")
        || t.contains("experimental")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AptCandidate {
    pub candidate: Option<String>,
    pub installed: Option<String>,
    pub stable: bool,
    pub unstable_sources: Vec<String>,
}

pub fn search_cmd(query: &str) -> SourceCommand {
    base_env(SourceCommand::new(
        "apt-cache",
        vec![
            "search".into(),
            "--names-only".into(),
            "--".into(),
            query.to_string(),
        ],
    ))
}

/// Parsea la salida de `apt-cache search --names-only`.
pub fn parse_search(output: &str, limit: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in output.lines() {
        if out.len() >= limit {
            break;
        }
        let Some((name, desc)) = line.split_once(" - ") else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.contains(' ') {
            continue;
        }
        out.push((name.to_string(), desc.trim().to_string()));
    }
    out
}

pub fn policy_cmd(names: &[String]) -> SourceCommand {
    let mut args = vec!["policy".to_string()];
    args.extend(names.iter().cloned());
    base_env(SourceCommand::new("apt-cache", args))
}

/// Parsea la salida de `apt-cache policy <paquetes...>`.
/// Formato: encabezado `paquete:` sin indentación, `  Candidate: X`,
/// tabla de versiones con líneas de 5 espacios (versión) y 8 espacios (fuente).
pub fn parse_policy(output: &str) -> HashMap<String, AptCandidate> {
    let mut map: HashMap<String, AptCandidate> = HashMap::new();
    let mut current: Option<String> = None;
    let mut in_candidate_version = false;
    for line in output.lines() {
        let leading = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if leading == 0 {
            if let Some(name) = trimmed.strip_suffix(':') {
                if !name.contains(' ') {
                    let entry = map.entry(name.to_string()).or_default();
                    entry.stable = true;
                    entry.candidate = None;
                    entry.installed = None;
                    entry.unstable_sources.clear();
                    current = Some(name.to_string());
                    in_candidate_version = false;
                }
            }
            continue;
        }
        let Some(pkg) = current.as_deref() else {
            continue;
        };
        if let Some(rest) = trimmed.strip_prefix("Candidate:") {
            let entry = map.entry(pkg.to_string()).or_default();
            let v = rest.trim();
            entry.candidate = if v == "(none)" || v.is_empty() {
                None
            } else {
                Some(v.to_string())
            };
            in_candidate_version = false;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Installed:") {
            let entry = map.entry(pkg.to_string()).or_default();
            let v = rest.trim();
            entry.installed = if v == "(none)" || v.is_empty() {
                None
            } else {
                Some(v.to_string())
            };
            continue;
        }
        if trimmed == "Version table:" {
            continue;
        }
        let entry = map.entry(pkg.to_string()).or_default();
        let candidate_version = entry.candidate.clone();
        // Línea de versión: la del candidato instalado lleva `***` (con 1 o más
        // espacios delante según la versión de APT) y las demás van indentadas
        // dentro de la tabla (menos de 8 espacios). Las líneas de fuente tienen
        // 8 o más espacios.
        let is_version_line = trimmed.starts_with("***")
            || (!trimmed.starts_with("***") && leading >= 4 && leading < 8);
        if is_version_line {
            let rest = trimmed.trim_start_matches("***").trim();
            let version = rest.split_whitespace().next().unwrap_or("");
            in_candidate_version = Some(version.to_string()) == candidate_version;
            continue;
        }
        // Línea de fuente: 8 o más espacios.
        if leading >= 8 && in_candidate_version {
            let tokens: Vec<&str> = trimmed.split_whitespace().collect();
            // Las líneas de origen contienen una URL/ruta y luego la suite.
            let has_location = tokens
                .iter()
                .any(|t| t.contains("://") || t.starts_with("file:") || t.starts_with('/'));
            if has_location {
                for tok in &tokens {
                    if token_is_unstable(tok) {
                        entry.stable = false;
                        if !entry.unstable_sources.iter().any(|s| s == tok) {
                            entry.unstable_sources.push(tok.to_string());
                        }
                    }
                }
            }
        }
    }
    map
}

pub fn show_cmd(name: &str) -> SourceCommand {
    base_env(SourceCommand::new(
        "apt-cache",
        vec!["show".into(), "--no-all-versions".into(), name.to_string()],
    ))
}

/// Extrae descripción corta y homepage de la primera estrofa de `apt-cache show`.
pub fn parse_show(output: &str) -> Option<(String, Option<String>)> {
    let mut description: Option<String> = None;
    let mut homepage: Option<String> = None;
    let mut in_desc = false;
    for line in output.lines() {
        if line.trim().is_empty() {
            if description.is_some() {
                break;
            }
            in_desc = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix("Description:") {
            description = Some(rest.trim().to_string());
            in_desc = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("Description-en:") {
            if description.is_none() {
                description = Some(rest.trim().to_string());
            }
            in_desc = true;
            continue;
        }
        if in_desc && line.starts_with(' ') {
            continue;
        }
        in_desc = false;
        if let Some(rest) = line.strip_prefix("Homepage:") {
            let v = rest.trim();
            if !v.is_empty() {
                homepage = Some(v.to_string());
            }
        }
    }
    description.map(|d| (d, homepage))
}

pub fn candidate_to_info(
    name: &str,
    desc: &str,
    homepage: Option<String>,
    candidate: &AptCandidate,
) -> Option<PackageInfo> {
    let version = candidate.candidate.clone()?;
    Some(PackageInfo {
        source: SourceId::Apt,
        name: name.to_string(),
        version,
        description: desc.trim().to_string(),
        channel: "stable".to_string(),
        origin: SourceId::Apt.origin_os(),
        format: PackageFormat::System,
        homepage,
    })
}

pub fn install_cmds(name: &str, version: Option<&str>) -> Vec<SourceCommand> {
    let spec = match version {
        Some(v) if !v.trim().is_empty() => format!("{name}={}", v.trim()),
        _ => name.to_string(),
    };
    vec![base_env(
        SourceCommand::new(
            "apt-get",
            vec![
                "install".into(),
                "-y".into(),
                spec,
            ],
        )
        .with_env("DEBIAN_FRONTEND", "noninteractive")
        .elevated(),
    )]
}

pub fn remove_cmds(name: &str) -> Vec<SourceCommand> {
    vec![
        base_env(
            SourceCommand::new(
                "apt-get",
                vec!["remove".into(), "-y".into(), name.to_string()],
            )
            .with_env("DEBIAN_FRONTEND", "noninteractive")
            .elevated(),
        ),
        base_env(
            SourceCommand::new("apt-get", vec!["autoremove".into(), "-y".into()]).elevated(),
        ),
    ]
}

pub fn available_native() -> bool {
    which(&["apt-get"]).is_some() && which(&["apt-cache"]).is_some()
}

/// Filtro de versión estable usado por `wrench` para APT.
pub fn is_stable(info: &PackageInfo) -> bool {
    !crate::sources::model::version_looks_prerelease(&info.version)
}

pub fn kind_hint() -> &'static str {
    PackageFormat::System.as_str()
}

#[allow(dead_code)]
pub fn brew_kind_hint() -> Option<BrewKind> {
    None
}
