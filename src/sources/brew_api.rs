use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::error::{Result, WrenchError};
use crate::http::get_string;
use crate::paths::cache_root;
use crate::sources::model::{
    version_looks_prerelease, OriginOs, PackageFormat, PackageInfo, SourceId,
};

pub const FORMULA_INDEX_URL: &str = "https://formulae.brew.sh/api/formula.json";
pub const FORMULA_DETAIL_URL: &str = "https://formulae.brew.sh/api/formula";

#[derive(Debug, Clone)]
pub struct FormulaSummary {
    pub name: String,
    pub desc: String,
    pub version: String,
    pub homepage: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FormulaDetail {
    pub name: String,
    pub version: String,
    pub desc: String,
    pub homepage: Option<String>,
}

fn version_of(v: &Value) -> String {
    v.get("versions")
        .and_then(|x| x.get("stable"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

fn parse_summary(item: &Value) -> Option<FormulaSummary> {
    let name = item.get("name").and_then(|v| v.as_str())?.to_string();
    let version = version_of(item);
    Some(FormulaSummary {
        name,
        desc: item
            .get("desc")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        version,
        homepage: item
            .get("homepage")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
    })
}

pub fn parse_formula_index(json: &str) -> Vec<FormulaSummary> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_summary).collect()
}

pub fn parse_formula(json: &str) -> Option<FormulaDetail> {
    let v: Value = serde_json::from_str(json).ok()?;
    let name = v.get("name")?.as_str()?.to_string();
    Some(FormulaDetail {
        name,
        version: version_of(&v),
        desc: v
            .get("desc")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        homepage: v
            .get("homepage")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
    })
}

fn formula_index_cache() -> std::path::PathBuf {
    cache_root().join("brew-formula-index.json")
}

pub fn fetch_formula_index() -> Result<Vec<FormulaSummary>> {
    let cache = formula_index_cache();
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d < Duration::from_secs(24 * 3600))
        .unwrap_or(false);
    if fresh {
        if let Ok(content) = std::fs::read_to_string(&cache) {
            let parsed = parse_formula_index(&content);
            if !parsed.is_empty() {
                return Ok(parsed);
            }
        }
    }
    match get_string(FORMULA_INDEX_URL) {
        Ok(body) => {
            let parsed = parse_formula_index(&body);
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
                let parsed = parse_formula_index(&content);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }
            Err(err)
        }
    }
}

pub fn search_formula_index(index: &[FormulaSummary], query: &str, limit: usize) -> Vec<PackageInfo> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::new();
    for f in index {
        if out.len() >= limit {
            break;
        }
        if version_looks_prerelease(&f.version) || f.version.is_empty() {
            continue;
        }
        let matches = f.name.to_lowercase().contains(&q)
            || f.desc.to_lowercase().contains(&q);
        if !matches {
            continue;
        }
        out.push(PackageInfo {
            source: SourceId::Brew,
            name: f.name.clone(),
            version: f.version.clone(),
            description: f.desc.clone(),
            channel: "stable".to_string(),
            origin: OriginOs::MacOs,
            format: PackageFormat::Formula,
            homepage: f.homepage.clone(),
        });
    }
    out
}

pub fn fetch_formula(name: &str) -> Result<FormulaDetail> {
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@+_.-".contains(c));
    if !valid {
        return Err(WrenchError::msg(format!("Nombre de fórmula inválido: '{name}'")));
    }
    let url = format!("{FORMULA_DETAIL_URL}/{name}.json");
    let body = get_string(&url)?;
    parse_formula(&body)
        .ok_or_else(|| WrenchError::msg(format!("Respuesta de fórmula inválida para '{name}'")))
}

pub fn formula_to_package(f: &FormulaDetail) -> PackageInfo {
    PackageInfo {
        source: SourceId::Brew,
        name: f.name.clone(),
        version: if f.version.is_empty() {
            "latest".to_string()
        } else {
            f.version.clone()
        },
        description: f.desc.clone(),
        channel: "stable".to_string(),
        origin: OriginOs::MacOs,
        format: PackageFormat::Formula,
        homepage: f.homepage.clone(),
    }
}
