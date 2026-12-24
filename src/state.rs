use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::backend::Backend;
use crate::error::{Result, WrenchError};
use crate::paths::data_root;
use crate::sources::model::{PackageFormat, SourceId};

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Dependencia instalada por Wrench en el host para levantar un entorno
/// (por ejemplo `wine` vía apt/pacman o `wine-stable` vía brew).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostDep {
    pub name: String,
    /// `apt`, `pacman`, `brew`, `choco`, `container-image`...
    pub manager: String,
    /// `runtime` | `package`
    pub kind: String,
}

impl HostDep {
    pub fn runtime(name: &str, manager: &str) -> Self {
        Self {
            name: name.to_string(),
            manager: manager.to_string(),
            kind: "runtime".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentRecord {
    pub id: String,
    pub label: String,
    pub backend: Backend,
    #[serde(default)]
    pub root: Option<String>,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub wsl_distro: Option<String>,
    /// True si Wrench creó el entorno (contenedor/prefijo); false si reutiliza uno del host.
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub host_deps: Vec<HostDep>,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageRecord {
    pub key: String,
    pub source: SourceId,
    pub name: String,
    pub version: String,
    pub format: PackageFormat,
    pub backend: Backend,
    pub env_id: String,
    #[serde(default)]
    pub artifact: Option<String>,
    /// Claves de otros paquetes registrados de los que depende este paquete.
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub recipe_id: Option<String>,
    pub installed_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeRecord {
    pub id: String,
    pub name: String,
    pub target_dir: String,
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default)]
    pub created_dirs: Vec<String>,
    pub installed_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct State {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub packages: BTreeMap<String, PackageRecord>,
    #[serde(default)]
    pub environments: BTreeMap<String, EnvironmentRecord>,
    #[serde(default)]
    pub recipes: BTreeMap<String, RecipeRecord>,
}

fn default_schema() -> u32 {
    1
}

pub fn state_path() -> PathBuf {
    if let Ok(p) = std::env::var("WRENCH_STATE_FILE") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    data_root().join("state.json")
}

pub fn package_key(source: SourceId, name: &str) -> String {
    format!("{}:{}", source.as_str(), name.to_ascii_lowercase())
}

pub fn load_state() -> Result<State> {
    let path = state_path();
    if !path.is_file() {
        return Ok(State {
            schema_version: 1,
            ..State::default()
        });
    }
    let content = std::fs::read_to_string(&path)?;
    let state: State = serde_json::from_str(&content).map_err(|e| {
        WrenchError::msg(format!(
            "Estado de Wrench inválido en {}: {e}. Corrige o elimina el archivo.",
            path.display()
        ))
    })?;
    Ok(state)
}

pub fn save_state(state: &State) -> Result<()> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(state)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body)?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn find_packages<'a>(
    state: &'a State,
    query: &str,
    source: Option<SourceId>,
) -> Vec<&'a PackageRecord> {
    let q = query.trim().to_ascii_lowercase();
    state
        .packages
        .values()
        .filter(|p| source.map(|s| s == p.source).unwrap_or(true))
        .filter(|p| p.key.eq_ignore_ascii_case(&q) || p.name.eq_ignore_ascii_case(&q))
        .collect()
}

pub fn packages_in_environment<'a>(
    state: &'a State,
    env_id: &str,
    excluding: Option<&str>,
) -> Vec<&'a PackageRecord> {
    let mut out: Vec<&PackageRecord> = state
        .packages
        .values()
        .filter(|p| p.env_id == env_id)
        .filter(|p| excluding.map(|k| !p.key.eq_ignore_ascii_case(k)).unwrap_or(true))
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// Paquetes que declaran depender explícitamente de `key`.
pub fn explicit_dependents<'a>(state: &'a State, key: &str) -> Vec<&'a PackageRecord> {
    state
        .packages
        .values()
        .filter(|p| {
            !p.key.eq_ignore_ascii_case(key)
                && p.dependencies
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(key))
        })
        .collect()
}

/// Entornos que dependen de una dependencia del host (para no desinstalarla si
/// otro entorno todavía la usa).
pub fn host_dep_used_by_other_env(state: &State, dep: &HostDep, excluding_env: &str) -> bool {
    state
        .environments
        .values()
        .filter(|e| e.id != excluding_env)
        .any(|e| {
            e.host_deps
                .iter()
                .any(|d| d.name.eq_ignore_ascii_case(&dep.name) && d.manager == dep.manager)
        })
}

pub fn upsert_environment(state: &mut State, env: EnvironmentRecord) {
    match state.environments.get_mut(&env.id) {
        Some(existing) => {
            let merged_owned = existing.owned || env.owned;
            if existing.root.is_none() {
                existing.root = env.root;
            }
            if existing.host_deps.is_empty() && !env.host_deps.is_empty() {
                existing.host_deps = env.host_deps;
            }
            existing.owned = merged_owned;
            existing.label = env.label;
        }
        None => {
            state.environments.insert(env.id.clone(), env);
        }
    }
}

pub fn add_host_dep(env: &mut EnvironmentRecord, dep: HostDep) {
    if !env
        .host_deps
        .iter()
        .any(|d| d.name.eq_ignore_ascii_case(&dep.name) && d.manager == dep.manager)
    {
        env.host_deps.push(dep);
    }
}

/// Elimina un directorio de forma segura (solo si existe y es un directorio).
pub fn remove_dir_if_exists(path: &Path) -> std::io::Result<bool> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)?;
        Ok(true)
    } else if path.is_file() {
        std::fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}
