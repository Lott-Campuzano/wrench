use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::platform::{home_dir, resolve_python_program};
use crate::util::{find_in_path, run_capture};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolKey {
    #[serde(rename = "git")]
    Git,
    #[serde(rename = "node")]
    Node,
    #[serde(rename = "pnpm")]
    Pnpm,
    #[serde(rename = "npm")]
    Npm,
    #[serde(rename = "bun")]
    Bun,
    #[serde(rename = "python3")]
    Python3,
    #[serde(rename = "pip")]
    Pip,
    #[serde(rename = "php")]
    Php,
    #[serde(rename = "php-pdo_sqlite")]
    PhpPdoSqlite,
    #[serde(rename = "docker")]
    Docker,
    #[serde(rename = "ffmpeg")]
    Ffmpeg,
    #[serde(rename = "chromium")]
    Chromium,
    #[serde(rename = "audio-player")]
    AudioPlayer,
    #[serde(rename = "ableton-max-for-live")]
    AbletonMaxForLive,
}

impl ToolKey {
    pub const ALL: [ToolKey; 14] = [
        ToolKey::Git,
        ToolKey::Node,
        ToolKey::Pnpm,
        ToolKey::Npm,
        ToolKey::Bun,
        ToolKey::Python3,
        ToolKey::Pip,
        ToolKey::Php,
        ToolKey::PhpPdoSqlite,
        ToolKey::Docker,
        ToolKey::Ffmpeg,
        ToolKey::Chromium,
        ToolKey::AudioPlayer,
        ToolKey::AbletonMaxForLive,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            ToolKey::Git => "git",
            ToolKey::Node => "node",
            ToolKey::Pnpm => "pnpm",
            ToolKey::Npm => "npm",
            ToolKey::Bun => "bun",
            ToolKey::Python3 => "python3",
            ToolKey::Pip => "pip",
            ToolKey::Php => "php",
            ToolKey::PhpPdoSqlite => "php-pdo_sqlite",
            ToolKey::Docker => "docker",
            ToolKey::Ffmpeg => "ffmpeg",
            ToolKey::Chromium => "chromium",
            ToolKey::AudioPlayer => "audio-player",
            ToolKey::AbletonMaxForLive => "ableton-max-for-live",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequirementSpec {
    pub tool: ToolKey,
    #[serde(default)]
    pub min_version: Option<String>,
    pub optional: bool,
    #[serde(default)]
    pub install_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedTool {
    pub tool: ToolKey,
    pub available: bool,
    pub version: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightItem {
    pub requirement: RequirementSpec,
    pub detected: DetectedTool,
    pub satisfied: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub items: Vec<PreflightItem>,
    pub missing_required: Vec<PreflightItem>,
    pub missing_optional: Vec<PreflightItem>,
    pub ok: bool,
}

pub fn extract_semver(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'.' {
                let major = &raw[start..i];
                i += 1;
                let minor_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i > minor_start {
                    let minor = &raw[minor_start..i];
                    let mut patch = "0";
                    if i < bytes.len() && bytes[i] == b'.' {
                        let p_start = i + 1;
                        let mut j = p_start;
                        while j < bytes.len() && bytes[j].is_ascii_digit() {
                            j += 1;
                        }
                        if j > p_start {
                            patch = &raw[p_start..j];
                        }
                    }
                    return Some(format!("{major}.{minor}.{patch}"));
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn compare_semver(a: &str, b: &str) -> i32 {
    let parse = |s: &str| -> Vec<i64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<i64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let pa = parse(a);
    let pb = parse(b);
    for i in 0..3 {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return if x < y { -1 } else { 1 };
        }
    }
    0
}

fn probe(program: &str, args: &[&str]) -> Option<String> {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    run_capture(program, &owned)
}

fn probe_first(candidates: &[(&str, &[&str])]) -> Option<(String, String)> {
    for (prog, args) in candidates {
        if probe(prog, args).is_some() {
            let version = probe(prog, args).map(|raw| raw.replace('\n', " "));
            return Some((prog.to_string(), version.unwrap_or_default()));
        }
    }
    None
}

fn detect_simple(tool: ToolKey, candidates: &[(&str, &[&str])]) -> DetectedTool {
    match probe_first(candidates) {
        Some((prog, raw)) => {
            let version = extract_semver(&raw);
            let detail = if prog == tool.as_str() {
                raw
            } else {
                format!("{prog}: {raw}")
            };
            DetectedTool {
                tool,
                available: true,
                version,
                detail,
            }
        }
        None => DetectedTool {
            tool,
            available: false,
            version: None,
            detail: "no instalado".to_string(),
        },
    }
}

fn playwright_cache_exists() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(cache) = dirs::cache_dir() {
        candidates.push(cache.join("ms-playwright"));
    }
    candidates.push(home_dir().join(".cache").join("ms-playwright"));
    candidates.push(home_dir().join("Library").join("Caches").join("ms-playwright"));
    candidates.into_iter().find(|p| p.is_dir())
}

pub fn detect_tool(tool: ToolKey) -> DetectedTool {
    match tool {
        ToolKey::Git => detect_simple(tool, &[("git", &["--version"])]),
        ToolKey::Node => detect_simple(tool, &[("node", &["--version"])]),
        ToolKey::Pnpm => detect_simple(tool, &[("pnpm", &["--version"])]),
        ToolKey::Npm => detect_simple(tool, &[("npm", &["--version"])]),
        ToolKey::Bun => detect_simple(tool, &[("bun", &["--version"])]),
        ToolKey::Docker => detect_simple(tool, &[("docker", &["--version"])]),
        ToolKey::Ffmpeg => detect_simple(tool, &[("ffmpeg", &["-version"])]),
        ToolKey::Python3 => match resolve_python_program() {
            Some(prog) => {
                let args: Vec<String> = if prog == "py" {
                    vec!["-3".into(), "--version".into()]
                } else {
                    vec!["--version".into()]
                };
                let raw = run_capture(&prog, &args).unwrap_or_default();
                DetectedTool {
                    tool,
                    available: true,
                    version: extract_semver(&raw),
                    detail: format!("{prog}: {raw}"),
                }
            }
            None => DetectedTool {
                tool,
                available: false,
                version: None,
                detail: "no instalado".to_string(),
            },
        },
        ToolKey::Pip => {
            let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
            if let Some(py) = resolve_python_program() {
                let base = if py == "py" {
                    vec!["-3".to_string()]
                } else {
                    Vec::new()
                };
                let mut args = base.clone();
                args.extend(["-m".to_string(), "pip".to_string(), "--version".to_string()]);
                candidates.push((py, args));
            }
            candidates.push(("pip3".to_string(), vec!["--version".to_string()]));
            candidates.push(("pip".to_string(), vec!["--version".to_string()]));
            for (prog, args) in candidates {
                if let Some(raw) = run_capture(&prog, &args) {
                    return DetectedTool {
                        tool,
                        available: true,
                        version: extract_semver(&raw),
                        detail: raw,
                    };
                }
            }
            DetectedTool {
                tool,
                available: false,
                version: None,
                detail: "no instalado".to_string(),
            }
        }
        ToolKey::Php => detect_simple(tool, &[("php", &["-v"])]),
        ToolKey::PhpPdoSqlite => {
            let modules = probe("php", &["-m"]);
            let has_ext = modules
                .as_deref()
                .map(|m| {
                    m.split_whitespace()
                        .any(|w| w.eq_ignore_ascii_case("pdo_sqlite"))
                })
                .unwrap_or(false);
            DetectedTool {
                tool,
                available: has_ext,
                version: None,
                detail: if has_ext {
                    "extensión pdo_sqlite activa".to_string()
                } else {
                    "falta extensión PHP pdo_sqlite".to_string()
                },
            }
        }
        ToolKey::Chromium => {
            let mut candidates: Vec<(String, Vec<String>)> = vec![
                ("google-chrome".into(), vec!["--version".into()]),
                ("chromium".into(), vec!["--version".into()]),
                ("chromium-browser".into(), vec!["--version".into()]),
                ("chrome".into(), vec!["--version".into()]),
            ];
            if cfg!(windows) {
                for base in [
                    std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()),
                    std::env::var("ProgramFiles(x86)")
                        .unwrap_or_else(|_| r"C:\Program Files (x86)".into()),
                    std::env::var("LOCALAPPDATA").unwrap_or_default(),
                ] {
                    if base.is_empty() {
                        continue;
                    }
                    candidates.push((
                        format!(r"{base}\Google\Chrome\Application\chrome.exe"),
                        vec!["--version".into()],
                    ));
                }
                candidates.push((
                    "msedge".into(),
                    vec!["--version".into()],
                ));
            }
            for (prog, args) in &candidates {
                if let Some(raw) = run_capture(prog, args) {
                    return DetectedTool {
                        tool,
                        available: true,
                        version: extract_semver(&raw),
                        detail: format!("{prog}: {raw}"),
                    };
                }
            }
            if let Some(cache) = playwright_cache_exists() {
                return DetectedTool {
                    tool,
                    available: true,
                    version: None,
                    detail: format!("Playwright cache detectada en {}", cache.display()),
                };
            }
            DetectedTool {
                tool,
                available: false,
                version: None,
                detail: "no se encontró Google Chrome, Chromium ni caché de Playwright".to_string(),
            }
        }
        ToolKey::AudioPlayer => {
            if cfg!(target_os = "macos") {
                if let Some(bin) = find_in_path(&["afplay"]) {
                    return DetectedTool {
                        tool,
                        available: true,
                        version: None,
                        detail: format!("afplay ({})", bin.display()),
                    };
                }
            } else if cfg!(windows) {
                for name in ["ffplay.exe", "ffplay", "powershell.exe", "powershell", "pwsh.exe", "pwsh"] {
                    if let Some(bin) = find_in_path(&[name]) {
                        return DetectedTool {
                            tool,
                            available: true,
                            version: None,
                            detail: format!("{name} ({})", bin.display()),
                        };
                    }
                }
            } else {
                for name in ["paplay", "aplay", "ffplay", "mpv", "play"] {
                    if let Some(bin) = find_in_path(&[name]) {
                        return DetectedTool {
                            tool,
                            available: true,
                            version: None,
                            detail: format!("{name} ({})", bin.display()),
                        };
                    }
                }
            }
            DetectedTool {
                tool,
                available: false,
                version: None,
                detail: "sin reproductor CLI de audio detectado".to_string(),
            }
        }
        ToolKey::AbletonMaxForLive => {
            let home = home_dir();
            let candidates = [
                home.join("Music").join("Ableton").join("User Library"),
                home.join("Documents").join("Ableton").join("User Library"),
            ];
            let existing = candidates.iter().find(|p| p.exists());
            DetectedTool {
                tool,
                available: existing.is_some(),
                version: None,
                detail: match existing {
                    Some(p) => format!("User Library detectada: {}", p.display()),
                    None => "User Library de Ableton Live no detectada en este host".to_string(),
                },
            }
        }
    }
}

pub fn run_preflight(requirements: &[RequirementSpec]) -> PreflightReport {
    let items: Vec<PreflightItem> = requirements
        .iter()
        .map(|requirement| {
            let detected = detect_tool(requirement.tool);
            let mut satisfied = detected.available;
            let mut reason = if detected.available {
                detected.detail.clone()
            } else {
                format!("Falta {}", requirement.tool.as_str())
            };
            if satisfied {
                if let (Some(min), Some(version)) = (&requirement.min_version, &detected.version) {
                    if compare_semver(version, min) < 0 {
                        satisfied = false;
                        reason = format!(
                            "{} {} < mínimo {}",
                            requirement.tool.as_str(),
                            version,
                            min
                        );
                    }
                }
            }
            PreflightItem {
                requirement: requirement.clone(),
                detected,
                satisfied,
                reason,
            }
        })
        .collect();
    let missing_required: Vec<PreflightItem> = items
        .iter()
        .filter(|i| !i.satisfied && !i.requirement.optional)
        .cloned()
        .collect();
    let missing_optional: Vec<PreflightItem> = items
        .iter()
        .filter(|i| !i.satisfied && i.requirement.optional)
        .cloned()
        .collect();
    PreflightReport {
        ok: missing_required.is_empty(),
        items,
        missing_required,
        missing_optional,
    }
}

pub fn detect_all_environment_tools() -> Vec<DetectedTool> {
    ToolKey::ALL.iter().map(|t| detect_tool(*t)).collect()
}
