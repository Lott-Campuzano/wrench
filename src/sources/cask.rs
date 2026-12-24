use serde_json::Value;
use std::time::{Duration, SystemTime};

use crate::error::{Result, WrenchError};
use crate::http::get_string;
use crate::paths::cache_root;
use crate::sources::choco::ChocoEntry;
use crate::sources::model::{
    version_looks_prerelease, OriginOs, PackageFormat, PackageInfo, SourceId,
};

pub const CASK_INDEX_URL: &str = "https://formulae.brew.sh/api/cask.json";
pub const CASK_DETAIL_URL: &str = "https://formulae.brew.sh/api/cask";

#[derive(Debug, Clone)]
pub struct CaskSummary {
    pub token: String,
    pub name: String,
    pub desc: String,
    pub version: String,
    pub homepage: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CaskDetail {
    pub token: String,
    pub name: String,
    pub version: String,
    pub desc: String,
    pub homepage: Option<String>,
    pub url: String,
    pub sha256: Option<String>,
    /// Nombres de .app que instala (si se conocen).
    pub apps: Vec<String>,
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn names_of(v: &Value, key: &str) -> Vec<String> {
    match v.get(key) {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

pub fn parse_index(json: &str) -> Vec<CaskSummary> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(token) = item.get("token").and_then(|v| v.as_str()) else {
            continue;
        };
        let names = names_of(&item, "name");
        out.push(CaskSummary {
            token: token.to_string(),
            name: names.first().cloned().unwrap_or_else(|| token.to_string()),
            desc: item
                .get("desc")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            version: item.get("version").map(value_to_string).unwrap_or_default(),
            homepage: item
                .get("homepage")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
        });
    }
    out
}

pub fn parse_detail(json: &str) -> Option<CaskDetail> {
    let v: Value = serde_json::from_str(json).ok()?;
    let token = v.get("token")?.as_str()?.to_string();
    let names = names_of(&v, "name");
    let url = v.get("url")?.as_str()?.to_string();
    let sha256 = v
        .get("sha256")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty() && *s != ":no_check")
        .map(|s| s.to_string());
    let mut apps = Vec::new();
    if let Some(artifacts) = v.get("artifacts").and_then(|a| a.as_array()) {
        for art in artifacts {
            if let Some(arr) = art.get("app").and_then(|a| a.as_array()) {
                for a in arr {
                    if let Some(s) = a.as_str() {
                        apps.push(s.to_string());
                    }
                }
            }
        }
    }
    Some(CaskDetail {
        token,
        name: names.first().cloned().unwrap_or_else(|| "cask".to_string()),
        version: v.get("version").map(value_to_string).unwrap_or_default(),
        desc: v
            .get("desc")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        homepage: v
            .get("homepage")
            .and_then(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        url,
        sha256,
        apps,
    })
}

pub fn index_cache_path() -> std::path::PathBuf {
    cache_root().join("brew-cask-index.json")
}

/// Obtiene el índice de casks (caché de 24 h; si falla la red usa caché vencida).
pub fn fetch_index() -> Result<Vec<CaskSummary>> {
    let cache = index_cache_path();
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d < Duration::from_secs(24 * 3600))
        .unwrap_or(false);
    if fresh {
        if let Ok(content) = std::fs::read_to_string(&cache) {
            let parsed = parse_index(&content);
            if !parsed.is_empty() {
                return Ok(parsed);
            }
        }
    }
    match get_string(CASK_INDEX_URL) {
        Ok(body) => {
            let parsed = parse_index(&body);
            if !parsed.is_empty() {
                if let Some(parent) = cache.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&cache, &body);
            }
            Ok(parsed)
        }
        Err(err) => {
            if let Ok(content) = std::fs::read_to_string(&cache) {
                let parsed = parse_index(&content);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }
            Err(err)
        }
    }
}

pub fn search_index(index: &[CaskSummary], query: &str, limit: usize) -> Vec<PackageInfo> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::new();
    for c in index {
        if out.len() >= limit {
            break;
        }
        let matches = c.token.to_lowercase().contains(&q)
            || c.name.to_lowercase().contains(&q)
            || c.desc.to_lowercase().contains(&q);
        if !matches || version_looks_prerelease(&c.version) {
            continue;
        }
        out.push(summary_to_info(c));
    }
    out
}

pub fn summary_to_info(c: &CaskSummary) -> PackageInfo {
    PackageInfo {
        source: SourceId::Brew,
        name: c.token.clone(),
        version: if c.version.is_empty() {
            "latest".to_string()
        } else {
            c.version.clone()
        },
        description: c.desc.clone(),
        channel: "stable".to_string(),
        origin: OriginOs::MacOs,
        format: PackageFormat::Cask,
        homepage: c.homepage.clone(),
    }
}

pub fn fetch_detail(token: &str) -> Result<CaskDetail> {
    let valid = !token.is_empty()
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@+_.-".contains(c));
    if !valid {
        return Err(WrenchError::msg(format!("Token de cask inválido: '{token}'")));
    }
    let url = format!("{CASK_DETAIL_URL}/{token}.json");
    let body = get_string(&url)?;
    parse_detail(&body)
        .ok_or_else(|| WrenchError::msg(format!("Respuesta de cask inválida para '{token}'")))
}

pub fn detail_to_info(detail: &CaskDetail) -> PackageInfo {
    PackageInfo {
        source: SourceId::Brew,
        name: detail.token.clone(),
        version: if detail.version.is_empty() {
            "latest".to_string()
        } else {
            detail.version.clone()
        },
        description: detail.desc.clone(),
        channel: "stable".to_string(),
        origin: OriginOs::MacOs,
        format: PackageFormat::Cask,
        homepage: detail.homepage.clone(),
    }
}

/// Convierte una entrada de Chocolatey en `PackageInfo` (re-export útil).
pub fn choco_entry_info(entry: &ChocoEntry) -> PackageInfo {
    entry.to_package()
}
