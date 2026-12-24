use crate::sources::SourceCommand;
use crate::sources::model::{PackageFormat, PackageInfo, SourceId};
use crate::util::which;

fn base_env(cmd: SourceCommand) -> SourceCommand {
    cmd.with_env("LC_ALL", "C").with_env("LANG", "C")
}

pub fn base_env_public(cmd: SourceCommand) -> SourceCommand {
    base_env(cmd)
}

/// Repositorios oficiales estables de Arch Linux. Cualquier repo con
/// testing/staging/unstable queda fuera.
pub fn repo_is_stable(repo: &str) -> bool {
    let r = repo.to_ascii_lowercase();
    !(r.contains("testing")
        || r.contains("staging")
        || r.contains("unstable")
        || r.contains("community-test")
        || r.contains("kde-unstable")
        || r.contains("gnome-unstable"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPacmanPackage {
    pub repo: String,
    pub name: String,
    pub version: String,
    pub description: String,
}

pub fn search_cmd(query: &str) -> SourceCommand {
    base_env(SourceCommand::new(
        "pacman",
        vec!["-Ss".into(), "--".into(), query.to_string()],
    ))
}

/// Parsea `pacman -Ss` y descarta repos inestables.
pub fn parse_search(output: &str, limit: usize) -> Vec<RawPacmanPackage> {
    let mut out = Vec::new();
    let mut lines = output.lines().peekable();
    while let Some(line) = lines.next() {
        if out.len() >= limit {
            break;
        }
        if line.starts_with(char::is_whitespace) || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(repo_name) = parts.next() else {
            continue;
        };
        let Some((repo, name)) = repo_name.split_once('/') else {
            continue;
        };
        if !repo_is_stable(repo) {
            // aun así consumimos la descripción
            if lines.peek().map(|l| l.starts_with(char::is_whitespace)).unwrap_or(false) {
                lines.next();
            }
            continue;
        }
        let Some(version) = parts.next() else {
            continue;
        };
        let mut description = String::new();
        if let Some(next) = lines.peek() {
            if next.starts_with(char::is_whitespace) {
                description = next.trim().to_string();
                lines.next();
            }
        }
        out.push(RawPacmanPackage {
            repo: repo.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            description,
        });
    }
    out
}

pub fn info_cmd(name: &str) -> SourceCommand {
    base_env(SourceCommand::new("pacman", vec!["-Si".into(), name.to_string()]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPacmanInfo {
    pub repo: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub homepage: Option<String>,
}

fn parse_info_block(block: &str) -> Option<RawPacmanInfo> {
    let mut repo = String::new();
    let mut name = String::new();
    let mut version = String::new();
    let mut description = String::new();
    let mut homepage: Option<String> = None;
    for line in block.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "Repository" => repo = value.to_string(),
            "Name" => name = value.to_string(),
            "Version" => version = value.to_string(),
            "Description" => description = value.to_string(),
            "URL" => {
                if !value.is_empty() && value != "None" {
                    homepage = Some(value.to_string());
                }
            }
            _ => {}
        }
    }
    if name.is_empty() {
        return None;
    }
    Some(RawPacmanInfo {
        repo,
        name,
        version,
        description,
        homepage,
    })
}

pub fn parse_info(output: &str) -> Option<RawPacmanInfo> {
    let first = output
        .split("\n\n")
        .find(|b| !b.trim().is_empty())
        .unwrap_or(output);
    parse_info_block(first)
}

pub fn info_to_package(info: &RawPacmanInfo) -> PackageInfo {
    PackageInfo {
        source: SourceId::Pacman,
        name: info.name.clone(),
        version: info.version.clone(),
        description: info.description.clone(),
        channel: "stable".to_string(),
        origin: SourceId::Pacman.origin_os(),
        format: PackageFormat::System,
        homepage: info.homepage.clone(),
    }
}

pub fn install_cmd(name: &str) -> SourceCommand {
    base_env(
        SourceCommand::new(
            "pacman",
            vec![
                "-S".into(),
                "--noconfirm".into(),
                "--needed".into(),
                name.to_string(),
            ],
        )
        .elevated(),
    )
}

pub fn remove_cmd(name: &str) -> SourceCommand {
    base_env(
        SourceCommand::new(
            "pacman",
            vec![
                "-Rns".into(),
                "--noconfirm".into(),
                name.to_string(),
            ],
        )
        .elevated(),
    )
}

pub fn available_native() -> bool {
    which(&["pacman"]).is_some()
}
