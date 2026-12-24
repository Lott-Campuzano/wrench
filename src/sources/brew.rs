use serde_json::Value;

use crate::error::{Result, WrenchError};
use crate::sources::SourceCommand;
use crate::sources::model::{version_looks_prerelease, BrewKind, PackageFormat, PackageInfo, SourceId};
use crate::util::which;

pub const BREW_ENV: &[(&str, &str)] = &[
    ("HOMEBREW_NO_AUTO_UPDATE", "1"),
    ("HOMEBREW_NO_ANALYTICS", "1"),
    ("HOMEBREW_NO_ENV_HINTS", "1"),
    ("HOMEBREW_NO_INSTALL_CLEANUP", "1"),
];

fn brew_cmd(args: Vec<String>) -> SourceCommand {
    let mut cmd = SourceCommand::new("brew", args);
    for (k, v) in BREW_ENV {
        cmd = cmd.with_env(*k, *v);
    }
    cmd
}

pub fn available_native() -> bool {
    which(&["brew"]).is_some()
}

pub fn update_cmd() -> SourceCommand {
    brew_cmd(vec!["update".into()])
}

pub fn search_cmd(kind: BrewKind, query: &str) -> SourceCommand {
    let flag = match kind {
        BrewKind::Formula => "--formula",
        BrewKind::Cask => "--cask",
    };
    brew_cmd(vec!["search".into(), flag.into(), query.to_string()])
}

/// Extrae nombres de paquetes de la salida de `brew search`.
pub fn parse_search_names(output: &str) -> Vec<String> {
    let mut names = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("==>")
            || line.starts_with("If you meant")
            || line.starts_with("Error")
            || line.starts_with("Warning")
        {
            continue;
        }
        for tok in line.split_whitespace() {
            let name = tok.trim();
            if name.is_empty() {
                continue;
            }
            let valid = name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "@+_.-/:".contains(c));
            if valid && !names.iter().any(|n: &String| n == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

pub fn info_cmd(kind: BrewKind, names: &[String]) -> SourceCommand {
    let flag = match kind {
        BrewKind::Formula => "--formula",
        BrewKind::Cask => "--cask",
    };
    let mut args = vec!["info".into(), "--json=v2".into(), flag.into()];
    args.extend(names.iter().cloned());
    brew_cmd(args)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrewPkgInfo {
    pub kind: BrewKind,
    pub name: String,
    pub version: String,
    pub description: String,
    pub homepage: Option<String>,
}

fn stable_version(raw: &str) -> Option<String> {
    let v = raw.trim();
    if v.is_empty() || v == "null" || version_looks_prerelease(v) {
        None
    } else {
        Some(v.to_string())
    }
}

pub fn parse_info(output: &str, kind: BrewKind) -> Vec<BrewPkgInfo> {
    let Ok(root) = serde_json::from_str::<Value>(output) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match kind {
        BrewKind::Formula => {
            let Some(arr) = root.get("formulae").and_then(|v| v.as_array()) else {
                return out;
            };
            for f in arr {
                let Some(name) = f.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let version_raw = f
                    .pointer("/versions/stable")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let Some(version) = stable_version(version_raw) else {
                    continue;
                };
                let description = f
                    .get("desc")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let homepage = f
                    .get("homepage")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                out.push(BrewPkgInfo {
                    kind,
                    name: name.to_string(),
                    version,
                    description,
                    homepage,
                });
            }
        }
        BrewKind::Cask => {
            let Some(arr) = root.get("casks").and_then(|v| v.as_array()) else {
                return out;
            };
            for c in arr {
                let Some(token) = c.get("token").and_then(|v| v.as_str()) else {
                    continue;
                };
                let version_raw = c.get("version").and_then(|v| v.as_str()).unwrap_or("");
                let Some(version) = stable_version(version_raw) else {
                    continue;
                };
                let description = c
                    .get("desc")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let homepage = c
                    .get("homepage")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                out.push(BrewPkgInfo {
                    kind,
                    name: token.to_string(),
                    version,
                    description,
                    homepage,
                });
            }
        }
    }
    out
}

pub fn to_package(info: &BrewPkgInfo) -> PackageInfo {
    PackageInfo {
        source: SourceId::Brew,
        name: info.name.clone(),
        version: info.version.clone(),
        description: info.description.clone(),
        channel: "stable".to_string(),
        origin: match info.kind {
            BrewKind::Formula => SourceId::Brew.origin_os(),
            BrewKind::Cask => crate::sources::model::OriginOs::MacOs,
        },
        format: match info.kind {
            BrewKind::Formula => PackageFormat::Formula,
            BrewKind::Cask => PackageFormat::Cask,
        },
        homepage: info.homepage.clone(),
    }
}

pub fn install_cmd(kind: BrewKind, name: &str) -> SourceCommand {
    match kind {
        BrewKind::Formula => brew_cmd(vec!["install".into(), name.to_string()]),
        BrewKind::Cask => brew_cmd(vec!["install".into(), "--cask".into(), name.to_string()]),
    }
}

pub fn remove_cmds(kind: BrewKind, name: &str) -> Vec<SourceCommand> {
    match kind {
        BrewKind::Formula => vec![
            brew_cmd(vec!["uninstall".into(), name.to_string()]),
            brew_cmd(vec!["autoremove".into()]),
        ],
        BrewKind::Cask => vec![brew_cmd(vec![
            "uninstall".into(),
            "--cask".into(),
            name.to_string(),
        ])],
    }
}

pub fn info_single(kind: BrewKind, name: &str) -> Result<BrewPkgInfo> {
    let out = crate::util::capture_command(&info_cmd(kind, &[name.to_string()]))?;
    parse_info(&out, kind)
        .into_iter()
        .find(|i| i.name == name)
        .ok_or_else(|| {
            WrenchError::not_found(format!(
                "Homebrew no devolvió información estable para '{}' ({})",
                name,
                kind.as_str()
            ))
        })
}
