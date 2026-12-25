use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{Result, WrenchError};
use crate::preflight::RequirementSpec;

pub const EMBEDDED_SCHEMA: &str = include_str!("../../registry/schema.json");

pub const EMBEDDED_PACKAGES: &[(&str, &str)] = &[
    (
        "behemoth.json",
        include_str!("../../registry/packages/behemoth.json"),
    ),
    (
        "mini-cloud.json",
        include_str!("../../registry/packages/mini-cloud.json"),
    ),
    (
        "nostalgia.json",
        include_str!("../../registry/packages/nostalgia.json"),
    ),
    (
        "oc-1-studio.json",
        include_str!("../../registry/packages/oc-1-studio.json"),
    ),
    (
        "openmax.json",
        include_str!("../../registry/packages/openmax.json"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecipeKind {
    DesignSystem,
    QaSuite,
    WebApp,
    AudioDevices,
    CliTui,
}

impl RecipeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecipeKind::DesignSystem => "design-system",
            RecipeKind::QaSuite => "qa-suite",
            RecipeKind::WebApp => "web-app",
            RecipeKind::AudioDevices => "audio-devices",
            RecipeKind::CliTui => "cli-tui",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallStep {
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub only_if_missing: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StackRecipe {
    pub label: String,
    pub note: String,
    pub repositories: Vec<String>,
    pub packages: Vec<String>,
    pub install_steps: Vec<InstallStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackageRecipe {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repository: String,
    pub default_branch: String,
    pub kind: RecipeKind,
    #[serde(default)]
    pub supports_stack_selection: bool,
    pub requires: Vec<RequirementSpec>,
    #[serde(default)]
    pub stacks: BTreeMap<String, StackRecipe>,
    pub install_steps: Vec<InstallStep>,
    #[serde(default)]
    pub env_vars: Vec<String>,
    pub post_install_hint: String,
    #[serde(default)]
    pub audited_notes: Option<String>,
}

#[derive(Debug, Clone)]
pub enum RegistryOrigin {
    Embedded,
    Dir(String),
}

impl RegistryOrigin {
    pub fn label(&self) -> String {
        match self {
            RegistryOrigin::Embedded => "embebido en el binario".to_string(),
            RegistryOrigin::Dir(p) => p.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RegistryLoad {
    pub schema_present: bool,
    pub recipes: Vec<PackageRecipe>,
    pub errors: Vec<String>,
    pub origin: RegistryOrigin,
}

fn is_allowed_github_repo(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://github.com/") else {
        return false;
    };
    let mut parts = rest.split('/');
    let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    valid(owner) && valid(repo)
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Normaliza el nombre de un comando ejecutable (sin ruta ni extensión de Windows).
fn command_stem(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '(' | ')' | ';' | '&' | '|' | '<' | '>' | ','
            )
        })
        .trim();
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let lower = base.to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            return stem.to_string();
        }
    }
    lower
}

/// Gestores de paquetes JavaScript prohibidos por seguridad. Wrench solo usa pnpm.
fn forbidden_js_package_manager(raw: &str) -> Option<&'static str> {
    match command_stem(raw).as_str() {
        "npm" => Some("npm"),
        "npx" => Some("npx"),
        "yarn" | "yarnpkg" => Some("yarn"),
        "bun" | "bunx" => Some("bun"),
        _ => None,
    }
}

fn validate_step_package_manager(step: &InstallStep, ctx: &str, index: usize) -> std::result::Result<(), String> {
    if let Some(pm) = forbidden_js_package_manager(&step.command) {
        return Err(format!(
            "{ctx}: installSteps[{index}].command '{pm}' está prohibido por seguridad; usa 'pnpm' (p. ej. 'pnpm install' o 'pnpm exec ...')"
        ));
    }
    for (arg_index, arg) in step.args.iter().enumerate() {
        for token in arg.split_whitespace() {
            if let Some(pm) = forbidden_js_package_manager(token) {
                return Err(format!(
                    "{ctx}: installSteps[{index}].args[{arg_index}] invoca '{pm}', prohibido por seguridad; usa 'pnpm'"
                ));
            }
        }
    }
    Ok(())
}

fn validate_steps(steps: &[InstallStep], ctx: &str) -> std::result::Result<(), String> {
    for (i, step) in steps.iter().enumerate() {
        if step.label.trim().is_empty() {
            return Err(format!("{ctx}: installSteps[{i}].label vacío"));
        }
        if step.command.trim().is_empty() {
            return Err(format!("{ctx}: installSteps[{i}].command vacío"));
        }
        validate_step_package_manager(step, ctx, i)?;
    }
    Ok(())
}

fn reject_forbidden_requirement_tools(raw: &serde_json::Value) -> std::result::Result<(), String> {
    let Some(requires) = raw.get("requires").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    for req in requires {
        if let Some(tool) = req.get("tool").and_then(|v| v.as_str()) {
            let lower = tool.to_ascii_lowercase();
            if matches!(lower.as_str(), "npm" | "npx" | "yarn" | "bun") {
                return Err(format!(
                    "herramienta '{tool}' prohibida por seguridad; usa 'pnpm'"
                ));
            }
        }
    }
    Ok(())
}

pub fn validate_recipe(raw: serde_json::Value) -> std::result::Result<PackageRecipe, String> {
    reject_forbidden_requirement_tools(&raw)?;
    let recipe: PackageRecipe = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    if !valid_id(&recipe.id) {
        return Err(format!("campo 'id' mal formado ({})", recipe.id));
    }
    if recipe.name.trim().len() < 2 {
        return Err("campo 'name' demasiado corto".to_string());
    }
    if recipe.description.trim().len() < 10 {
        return Err("campo 'description' demasiado corto".to_string());
    }
    if !is_allowed_github_repo(&recipe.repository) {
        return Err(format!(
            "URL de repositorio no permitida ({})",
            recipe.repository
        ));
    }
    if recipe.default_branch.trim().is_empty() {
        return Err("campo 'defaultBranch' vacío".to_string());
    }
    if recipe.post_install_hint.trim().is_empty() {
        return Err("campo 'postInstallHint' vacío".to_string());
    }
    validate_steps(&recipe.install_steps, &recipe.id)?;
    for (stack_id, stack) in &recipe.stacks {
        if stack.label.trim().is_empty() || stack.note.trim().is_empty() {
            return Err(format!("stack '{stack_id}' sin label/note"));
        }
        validate_steps(&stack.install_steps, &format!("{}:{stack_id}", recipe.id))?;
    }
    if recipe.kind == RecipeKind::DesignSystem
        && recipe.supports_stack_selection
        && recipe.stacks.is_empty()
    {
        return Err("supportsStackSelection=true pero no hay stacks".to_string());
    }
    Ok(recipe)
}

/// Carga el registro: directorio explícito > WRENCH_REGISTRY_DIR > directorio
/// junto al ejecutable > registro embebido en el binario.
pub fn load_registry(explicit_dir: Option<&std::path::Path>) -> RegistryLoad {
    if let Some(dir) = explicit_dir {
        return load_from_dir(dir);
    }
    if let Ok(env_dir) = std::env::var("WRENCH_REGISTRY_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return load_from_dir(std::path::Path::new(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for cand in [
                parent.join("registry"),
                parent.join("..").join("share").join("wrench").join("registry"),
                parent.join("..").join("registry"),
            ] {
                if cand.join("packages").is_dir() {
                    return load_from_dir(&cand);
                }
            }
        }
    }
    load_embedded()
}

pub fn load_embedded() -> RegistryLoad {
    let mut recipes = Vec::new();
    let mut errors = Vec::new();
    for (name, content) in EMBEDDED_PACKAGES {
        match serde_json::from_str::<serde_json::Value>(content) {
            Ok(value) => match validate_recipe(value) {
                Ok(recipe) => recipes.push(recipe),
                Err(e) => errors.push(format!("{name}: {e}")),
            },
            Err(e) => errors.push(format!("{name}: JSON inválido: {e}")),
        }
    }
    recipes.sort_by(|a, b| a.id.cmp(&b.id));
    RegistryLoad {
        schema_present: true,
        recipes,
        errors,
        origin: RegistryOrigin::Embedded,
    }
}

pub fn load_from_dir(dir: &std::path::Path) -> RegistryLoad {
    let schema_present = dir.join("schema.json").is_file();
    let packages_dir = dir.join("packages");
    let mut recipes = Vec::new();
    let mut errors = Vec::new();
    if !packages_dir.is_dir() {
        errors.push(format!(
            "No existe el directorio de paquetes: {}",
            packages_dir.display()
        ));
    } else {
        let mut files: Vec<_> = std::fs::read_dir(&packages_dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        files.sort();
        for file in files {
            let label = file
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| file.display().to_string());
            match std::fs::read_to_string(&file) {
                Ok(content) => match serde_json::from_str::<serde_json::Value>(&content) {
                    Ok(value) => match validate_recipe(value) {
                        Ok(recipe) => recipes.push(recipe),
                        Err(e) => errors.push(format!("{label}: {e}")),
                    },
                    Err(e) => errors.push(format!("{label}: JSON inválido: {e}")),
                },
                Err(e) => errors.push(format!("{label}: no se pudo leer: {e}")),
            }
        }
    }
    recipes.sort_by(|a, b| a.id.cmp(&b.id));
    RegistryLoad {
        schema_present,
        recipes,
        errors,
        origin: RegistryOrigin::Dir(dir.display().to_string()),
    }
}

pub fn load_recipes_or_err(explicit_dir: Option<&std::path::Path>) -> Result<Vec<PackageRecipe>> {
    let load = load_registry(explicit_dir);
    if load.errors.is_empty() && load.schema_present {
        return Ok(load.recipes);
    }
    let mut problems = Vec::new();
    if !load.schema_present {
        problems.push("falta schema.json en el registro".to_string());
    }
    problems.extend(load.errors);
    Err(WrenchError::msg(format!(
        "Registro inválido: {}",
        problems.join("; ")
    )))
}

pub fn find_recipe<'a>(recipes: &'a [PackageRecipe], target: &str) -> Option<&'a PackageRecipe> {
    let normalized = target.trim().to_lowercase();
    recipes.iter().find(|r| r.id == normalized)
}
