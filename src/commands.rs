use std::collections::BTreeSet;
use std::io::{IsTerminal, Write};

use serde::Serialize;

use crate::backend::{self, Backend, RuntimeStatus};
use crate::error::{Result, WrenchError};
use crate::platform::{host_info, HostOs};
use crate::preflight::{self, DetectedTool, PreflightReport};
use crate::registry::{self};
use crate::runtime::{self, InstallRequest, PlannedStep};
use crate::sources::{
    self, apt, brew, cask, choco, model, model::*, pacman,
};
use crate::stacks::{self, NostalgiaStackId};
use crate::state::{
    self, now_unix, packages_in_environment, EnvironmentRecord, PackageRecord, RecipeRecord,
};
use crate::util;

// ===========================================================================
// Recetas (compatibilidad con la CLI original)
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub repository: String,
    pub default_branch: String,
    pub supports_stack_selection: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedRecipeStep {
    pub label: String,
    pub command: String,
    pub args: Vec<String>,
    pub skipped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeInstallResult {
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    pub preflight_ok: bool,
    pub planned_steps: Vec<PlannedRecipeStep>,
    pub missing_required: Vec<String>,
    pub missing_optional: Vec<String>,
    pub post_install_hint: String,
}

pub fn list_recipes(json_output: bool) -> Result<Vec<RecipeSummary>> {
    let recipes = registry::load_recipes_or_err(None)?;
    let summaries: Vec<RecipeSummary> = recipes
        .iter()
        .map(|r| RecipeSummary {
            id: r.id.clone(),
            name: r.name.clone(),
            kind: r.kind.as_str().to_string(),
            repository: r.repository.clone(),
            default_branch: r.default_branch.clone(),
            supports_stack_selection: r.supports_stack_selection,
            description: r.description.clone(),
        })
        .collect();
    if json_output {
        println!("{}", serde_json::to_string_pretty(&summaries)?);
        return Ok(summaries);
    }
    println!("=== Paquetes disponibles en Wrench (registry/packages/) ===\n");
    for r in &summaries {
        let stack_hint = if r.supports_stack_selection {
            " [stack: react | vanilla]"
        } else {
            ""
        };
        println!("  - {:<14} {}{}", r.id, r.name, stack_hint);
        println!("    {}", r.description);
        println!("    Repo: {} ({})\n", r.repository, r.default_branch);
    }
    Ok(summaries)
}

fn resolve_template(text: &str, target_dir: &str) -> String {
    text.replace("{targetDir}", target_dir)
}

pub fn install_recipe(
    target: &str,
    stack_flag: Option<&str>,
    dir: Option<&std::path::Path>,
    dry_run: bool,
    json_output: bool,
) -> Result<RecipeInstallResult> {
    let recipes = registry::load_recipes_or_err(None)?;
    let recipe = registry::find_recipe(&recipes, target).ok_or_else(|| {
        let available = recipes
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        WrenchError::not_found(format!(
            "Receta '{}' no encontrada en registry/. Disponibles: {}",
            target, available
        ))
    })?;

    let target_dir = match dir {
        Some(d) => {
            let abs = if d.is_absolute() {
                d.to_path_buf()
            } else {
                std::env::current_dir()?.join(d)
            };
            abs.to_string_lossy().to_string()
        }
        None => std::env::current_dir()?.to_string_lossy().to_string(),
    };

    let preflight = preflight::run_preflight(&recipe.requires);

    let mut chosen_stack: Option<NostalgiaStackId> = None;
    let mut steps: Vec<registry::InstallStep> = recipe.install_steps.clone();
    if recipe.supports_stack_selection && !recipe.stacks.is_empty() {
        let choice = stacks::select_target_stack(stack_flag, NostalgiaStackId::Vanilla)?;
        chosen_stack = Some(choice.id);
        if let Some(stack_recipe) = recipe.stacks.get(choice.id.as_str()) {
            steps = stack_recipe.install_steps.clone();
            if !json_output {
                println!("\nStack seleccionado: {}", stack_recipe.label);
                println!("  {}", stack_recipe.note);
            }
        }
    }

    let planned_steps: Vec<PlannedRecipeStep> = steps
        .iter()
        .map(|step| {
            let resolved_cmd = resolve_template(&step.command, &target_dir);
            let resolved_args: Vec<String> = step
                .args
                .iter()
                .map(|a| resolve_template(a, &target_dir))
                .collect();
            let check_path = step
                .only_if_missing
                .as_ref()
                .map(|p| resolve_template(p, &target_dir));
            let already_present = check_path
                .as_ref()
                .map(|p| std::path::Path::new(p).exists())
                .unwrap_or(false);
            PlannedRecipeStep {
                label: step.label.clone(),
                command: resolved_cmd,
                args: resolved_args,
                skipped: already_present,
                reason: if already_present {
                    Some(format!("ya existe ({})", check_path.unwrap_or_default()))
                } else {
                    None
                },
            }
        })
        .collect();

    if !json_output {
        println!("\n=== Wrench Install: {} ({}) ===", recipe.name, recipe.id);
        println!(
            "Repositorio: {} (rama {})",
            recipe.repository, recipe.default_branch
        );
        println!("\nPreflight de dependencias:");
        for item in &preflight.items {
            let tag = if item.satisfied {
                "OK"
            } else if item.requirement.optional {
                "OPCIONAL"
            } else {
                "FALTA"
            };
            println!("  [{tag}] {}: {}", item.requirement.tool.as_str(), item.reason);
            if !item.satisfied {
                if let Some(hint) = &item.requirement.install_hint {
                    println!("        -> {hint}");
                }
            }
        }
    }

    if !preflight.ok && !dry_run {
        let missing = preflight
            .missing_required
            .iter()
            .map(|m| m.requirement.tool.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(WrenchError::msg(format!(
            "Preflight bloqueado: faltan dependencias obligatorias ({missing})."
        )));
    }

    if !json_output {
        println!(
            "\nPlan de ejecución ({}):",
            if dry_run { "DRY-RUN" } else { "EJECUTANDO" }
        );
    }

    let mut created_dirs: Vec<String> = Vec::new();
    for step in &planned_steps {
        if step.skipped {
            if !json_output {
                println!(
                    "  [SKIP] {} — {}",
                    step.label,
                    step.reason.clone().unwrap_or_default()
                );
            }
            continue;
        }
        if dry_run {
            if !json_output {
                let cmd = format!("{} {}", step.command, step.args.join(" "));
                println!("  [PLAN] {}: {cmd}", step.label);
            }
            continue;
        }
        if !json_output {
            println!("  [RUN ] {}...", step.label);
        }
        let spec = util::CommandSpec::new(step.command.clone(), step.args.clone());
        util::run_streaming(&spec)?;
        // Registrar directorios creados por clones para poder desinstalar la receta
        if step.command == "git" && step.args.first().map(|a| a == "clone").unwrap_or(false) {
            if let Some(dest) = step.args.last() {
                created_dirs.push(dest.clone());
            }
        }
    }

    let hint = resolve_template(&recipe.post_install_hint, &target_dir);
    if !json_output {
        println!("\nSiguiente paso: {hint}");
    }

    if !dry_run {
        let mut st = state::load_state()?;
        let key = format!("recipe:{}", recipe.id);
        let mut merged = created_dirs.clone();
        if let Some(prev) = st.recipes.get(&key) {
            for d in &prev.created_dirs {
                if !merged.contains(d) {
                    merged.push(d.clone());
                }
            }
        }
        st.recipes.insert(
            key,
            RecipeRecord {
                id: recipe.id.clone(),
                name: recipe.name.clone(),
                target_dir: target_dir.clone(),
                stack: chosen_stack.map(|s| s.as_str().to_string()),
                created_dirs: merged,
                installed_at: now_unix(),
            },
        );
        state::save_state(&st)?;
    }

    let result = RecipeInstallResult {
        target: recipe.id.clone(),
        stack: chosen_stack.map(|s| s.as_str().to_string()),
        preflight_ok: preflight.ok,
        planned_steps,
        missing_required: preflight
            .missing_required
            .iter()
            .map(|m| m.requirement.tool.as_str().to_string())
            .collect(),
        missing_optional: preflight
            .missing_optional
            .iter()
            .map(|m| m.requirement.tool.as_str().to_string())
            .collect(),
        post_install_hint: hint,
    };
    if json_output {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    Ok(result)
}

// ===========================================================================
// Doctor / fuentes / runtimes
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub ok: bool,
    pub schema_present: bool,
    pub recipes_count: usize,
    pub recipes_valid: bool,
    pub recipe_errors: Vec<String>,
    pub tools: Vec<DetectedTool>,
    pub host: serde_json::Value,
    pub runtimes: Vec<RuntimeStatus>,
    pub registry_origin: String,
}

pub fn doctor(json_output: bool) -> DoctorReport {
    let load = registry::load_registry(None);
    let schema_present = load.schema_present;
    let recipe_errors = load.errors.clone();
    let recipes_count = load.recipes.len();
    let recipes_valid = recipe_errors.is_empty();
    let tools = preflight::detect_all_environment_tools();
    let runtimes = backend::runtime_statuses();
    let report = DoctorReport {
        ok: schema_present && recipes_valid,
        schema_present,
        recipes_count,
        recipes_valid,
        recipe_errors: recipe_errors.clone(),
        tools: tools.clone(),
        host: host_info_value(),
        runtimes: runtimes.clone(),
        registry_origin: load.origin.label(),
    };
    if json_output {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("[wrench] Error serializando doctor: {e}"),
        }
    } else {
        println!("=== Wrench Doctor — Diagnóstico del Entorno y Registro ===\n");
        println!(
            "Host: {} ({}) · registro: {}",
            host_info().os_name,
            host_info().arch,
            report.registry_origin
        );
        println!(
            "Schema registry/schema.json : {}",
            if schema_present { "OK" } else { "FALTA" }
        );
        println!(
            "Recetas válidas en registry : {} ({})",
            recipes_count,
            if recipes_valid { "OK" } else { "ERROR" }
        );
        for e in &recipe_errors {
            eprintln!("  [ERROR] {e}");
        }
        println!("\nRuntimes y capas de compatibilidad:");
        for r in &runtimes {
            let status = if r.available { "OK   " } else { "FALTA" };
            println!("  [{status}] {:<14} {}", r.id, r.detail);
        }
        println!("\nRuntimes y herramientas detectadas:");
        for t in &tools {
            let status = if t.available { "OK   " } else { "FALTA" };
            println!("  [{status}] {:<22} {}", t.tool.as_str(), t.detail);
        }
    }
    report
}

fn host_info_value() -> serde_json::Value {
    serde_json::to_value(host_info()).unwrap_or(serde_json::Value::Null)
}

pub fn sources_status(json_output: bool) -> Result<()> {
    let rows = vec![
        serde_json::json!({
            "source": "apt",
            "manager": "apt-get / apt-cache",
            "channel": "stable (Debian/Ubuntu)",
            "format": "system",
            "origins": ["linux-debian"],
            "backends": ["native", "wsl", "container"]
        }),
        serde_json::json!({
            "source": "pacman",
            "manager": "pacman",
            "channel": "stable (repos oficiales Arch, sin testing/staging)",
            "format": "system",
            "origins": ["linux-arch"],
            "backends": ["native", "wsl", "container"]
        }),
        serde_json::json!({
            "source": "brew",
            "manager": "brew",
            "channel": "stable (formulae y casks sin prerelease)",
            "format": "formula | cask",
            "origins": ["macos", "linux"],
            "backends": ["native", "wsl (formula)", "wsm (cask en Windows)", "wsm-linux/lsm/darling (cask en Linux)"]
        }),
        serde_json::json!({
            "source": "choco",
            "manager": "choco / feed comunitario OData",
            "channel": "stable (IsLatestVersion, sin prerelease)",
            "format": "system",
            "origins": ["windows"],
            "backends": ["native (Windows)", "wine (Linux/macOS)", "proton (Linux/macOS)"]
        }),
    ];
    if json_output {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    println!("=== Fuentes soportadas por Wrench (solo canales estables) ===\n");
    println!("  {:<8} {:<28} {}", "Fuente", "Gestor", "Backends");
    for r in &rows {
        println!(
            "  {:<8} {:<28} {}",
            r["source"].as_str().unwrap_or(""),
            r["manager"].as_str().unwrap_or(""),
            r["backends"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default()
        );
    }
    println!("\nCanales: solo versiones estables. APT excluye suites unstable/experimental/testing/sid/rc/alpha/beta;");
    println!("pacman excluye testing/staging/unstable; Homebrew rechaza prerelease; Chocolatey usa IsLatestVersion.");
    Ok(())
}

pub fn runtimes_status(json_output: bool) -> Result<()> {
    let statuses = backend::runtime_statuses();
    if json_output {
        println!("{}", serde_json::to_string_pretty(&statuses)?);
        return Ok(());
    }
    println!("=== Runtimes y capas de compatibilidad ===\n");
    for s in &statuses {
        let status = if s.available { "OK   " } else { "FALTA" };
        println!("  [{status}] {:<12} {}", s.id, s.detail);
        println!("               usado para: {}", s.used_for.join(", "));
    }
    Ok(())
}

// ===========================================================================
// Resolución de fuentes y metadatos de paquetes
// ===========================================================================

fn parse_source_strict(raw: &str) -> Result<SourceId> {
    SourceId::parse(raw).ok_or_else(|| {
        WrenchError::msg(format!(
            "Fuente desconocida: '{raw}'. Válidas: apt, pacman, brew, choco"
        ))
    })
}

fn parse_source_list(raw: Option<&str>) -> Result<Vec<SourceId>> {
    let Some(raw) = raw else {
        return Ok(SourceId::ALL.to_vec());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") || trimmed == "*" {
        return Ok(SourceId::ALL.to_vec());
    }
    let mut out = Vec::new();
    for part in trimmed.split(',') {
        let s = parse_source_strict(part)?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

fn split_source_prefix(name: &str) -> (Option<SourceId>, String) {
    if let Some((prefix, rest)) = name.split_once(':') {
        if let Some(source) = SourceId::parse(prefix) {
            if !rest.trim().is_empty() {
                return (Some(source), rest.trim().to_string());
            }
        }
    }
    (None, name.trim().to_string())
}

fn backend_is_native_choice(backend: Option<&str>) -> bool {
    match backend {
        None => true,
        Some(b) => {
            let b = b.trim().to_ascii_lowercase();
            b.is_empty() || b == "auto" || b == "native" || b == "nativo"
        }
    }
}

fn info_apt_via_backend(name: &str, backend: Option<&str>) -> Result<PackageInfo> {
    let policy_out = runtime::capture_in_backend(
        SourceId::Apt,
        PackageFormat::System,
        backend,
        &apt::policy_cmd(&[name.to_string()]),
    )?;
    let policies = apt::parse_policy(&policy_out);
    let Some(candidate) = policies.get(name) else {
        return Err(WrenchError::not_found(format!("apt:{name}")));
    };
    if !candidate.stable {
        return Err(WrenchError::unstable(format!(
            "apt:{name} (fuentes: {})",
            candidate.unstable_sources.join(", ")
        )));
    }
    if candidate.candidate.is_none() {
        return Err(WrenchError::not_found(format!("apt:{name}")));
    }
    let show = runtime::capture_in_backend(
        SourceId::Apt,
        PackageFormat::System,
        backend,
        &apt::show_cmd(name),
    )
    .unwrap_or_default();
    let (desc, homepage) = apt::parse_show(&show).unwrap_or_default();
    let info = apt::candidate_to_info(name, &desc, homepage, candidate)
        .ok_or_else(|| WrenchError::not_found(format!("apt:{name}")))?;
    if !apt::is_stable(&info) {
        return Err(WrenchError::unstable(format!("apt:{name} {}", info.version)));
    }
    Ok(info)
}

fn info_pacman_via_backend(name: &str, backend: Option<&str>) -> Result<PackageInfo> {
    let out = runtime::capture_in_backend(
        SourceId::Pacman,
        PackageFormat::System,
        backend,
        &pacman::info_cmd(name),
    )?;
    let raw = pacman::parse_info(&out)
        .ok_or_else(|| WrenchError::not_found(format!("pacman:{name}")))?;
    if !pacman::repo_is_stable(&raw.repo) {
        return Err(WrenchError::unstable(format!(
            "pacman:{name} (repo {})",
            raw.repo
        )));
    }
    if model::version_looks_prerelease(&raw.version) {
        return Err(WrenchError::unstable(format!(
            "pacman:{name} {}",
            raw.version
        )));
    }
    Ok(pacman::info_to_package(&raw))
}

fn search_apt_via_backend(query: &str, limit: usize, backend: Option<&str>) -> Result<Vec<PackageInfo>> {
    let out = runtime::capture_in_backend(
        SourceId::Apt,
        PackageFormat::System,
        backend,
        &apt::search_cmd(query),
    )?;
    let names: Vec<String> = apt::parse_search(&out, limit.max(1) * 2)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let policy_out = runtime::capture_in_backend(
        SourceId::Apt,
        PackageFormat::System,
        backend,
        &apt::policy_cmd(&names),
    )
    .unwrap_or_default();
    let policies = apt::parse_policy(&policy_out);
    let mut result = Vec::new();
    for name in names {
        if result.len() >= limit {
            break;
        }
        let Some(candidate) = policies.get(&name) else {
            continue;
        };
        if !candidate.stable || candidate.candidate.is_none() {
            continue;
        }
        let show = runtime::capture_in_backend(
            SourceId::Apt,
            PackageFormat::System,
            backend,
            &apt::show_cmd(&name),
        )
        .unwrap_or_default();
        let (desc, homepage) = apt::parse_show(&show).unwrap_or_default();
        if let Some(info) = apt::candidate_to_info(&name, &desc, homepage, candidate) {
            if apt::is_stable(&info) {
                result.push(info);
            }
        }
    }
    Ok(result)
}

fn search_pacman_via_backend(query: &str, limit: usize, backend: Option<&str>) -> Result<Vec<PackageInfo>> {
    let out = runtime::capture_in_backend(
        SourceId::Pacman,
        PackageFormat::System,
        backend,
        &pacman::search_cmd(query),
    )?;
    Ok(pacman::parse_search(&out, limit.max(1))
        .into_iter()
        .filter(|p| !model::version_looks_prerelease(&p.version))
        .map(|p| PackageInfo {
            source: SourceId::Pacman,
            name: p.name,
            version: p.version,
            description: p.description,
            channel: "stable".to_string(),
            origin: OriginOs::LinuxArch,
            format: PackageFormat::System,
            homepage: None,
        })
        .take(limit)
        .collect())
}

fn package_info(source: SourceId, name: &str, backend: Option<&str>) -> Result<PackageInfo> {
    match source {
        SourceId::Apt => {
            if backend_is_native_choice(backend)
                && backend::native_available(SourceId::Apt, PackageFormat::System)
            {
                sources::info_native(SourceId::Apt, name)
            } else {
                info_apt_via_backend(name, backend)
            }
        }
        SourceId::Pacman => {
            if backend_is_native_choice(backend)
                && backend::native_available(SourceId::Pacman, PackageFormat::System)
            {
                sources::info_native(SourceId::Pacman, name)
            } else {
                info_pacman_via_backend(name, backend)
            }
        }
        SourceId::Brew | SourceId::Choco => sources::info_native(source, name),
    }
}

fn search_one(
    source: SourceId,
    query: &str,
    limit: usize,
    backend: Option<&str>,
) -> Result<Vec<PackageInfo>> {
    match source {
        SourceId::Apt => {
            if backend_is_native_choice(backend)
                && backend::native_available(SourceId::Apt, PackageFormat::System)
            {
                sources::search_native(SourceId::Apt, query, limit)
            } else {
                search_apt_via_backend(query, limit, backend)
            }
        }
        SourceId::Pacman => {
            if backend_is_native_choice(backend)
                && backend::native_available(SourceId::Pacman, PackageFormat::System)
            {
                sources::search_native(SourceId::Pacman, query, limit)
            } else {
                search_pacman_via_backend(query, limit, backend)
            }
        }
        SourceId::Brew => {
            if matches!(HostOs::current(), HostOs::MacOs | HostOs::Linux)
                && brew::available_native()
            {
                sources::search_native(SourceId::Brew, query, limit)
            } else {
                sources::search_remote(SourceId::Brew, query, limit)
            }
        }
        SourceId::Choco => {
            if HostOs::current() == HostOs::Windows && choco::available_native() {
                sources::search_native(SourceId::Choco, query, limit)
            } else {
                sources::search_remote(SourceId::Choco, query, limit)
            }
        }
    }
}

fn default_source_priority() -> Vec<SourceId> {
    let mut order: Vec<SourceId> = Vec::new();
    let mut push = |s: SourceId| {
        if !order.contains(&s) {
            order.push(s);
        }
    };
    match HostOs::current() {
        HostOs::Windows => {
            push(SourceId::Choco);
            push(SourceId::Brew);
            push(SourceId::Apt);
            push(SourceId::Pacman);
        }
        HostOs::MacOs => {
            push(SourceId::Brew);
            push(SourceId::Choco);
            push(SourceId::Apt);
            push(SourceId::Pacman);
        }
        HostOs::Linux => {
            if backend::native_available(SourceId::Apt, PackageFormat::System) {
                push(SourceId::Apt);
            }
            if backend::native_available(SourceId::Pacman, PackageFormat::System) {
                push(SourceId::Pacman);
            }
            if backend::native_available(SourceId::Brew, PackageFormat::Formula) {
                push(SourceId::Brew);
            }
            push(SourceId::Choco);
            push(SourceId::Brew);
            push(SourceId::Apt);
            push(SourceId::Pacman);
        }
    }
    order
}

fn infer_package_info(
    raw_name: &str,
    source: Option<&str>,
    backend: Option<&str>,
) -> Result<(SourceId, PackageInfo)> {
    let (prefix_source, name) = split_source_prefix(raw_name);
    let explicit = match source {
        Some(s) => Some(parse_source_strict(s)?),
        None => prefix_source,
    };
    if let Some(src) = explicit {
        let info = package_info(src, &name, backend)?;
        return Ok((src, info));
    }
    let mut errors: Vec<String> = Vec::new();
    for src in default_source_priority() {
        match package_info(src, &name, backend) {
            Ok(info) => return Ok((src, info)),
            Err(e) => errors.push(format!("{}: {}", src.as_str(), e)),
        }
    }
    Err(WrenchError::not_found(format!(
        "No se encontró '{}' en ninguna fuente. Detalle: {}",
        name,
        errors.join(" | ")
    )))
}

// ===========================================================================
// pkg search / info
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOutput {
    pub query: String,
    pub results: Vec<PackageInfo>,
    pub warnings: Vec<String>,
}

pub fn pkg_search(
    query: &str,
    source_arg: Option<&str>,
    backend: Option<&str>,
    limit: usize,
    json_output: bool,
) -> Result<SearchOutput> {
    let sources = parse_source_list(source_arg)?;
    let limit = limit.max(1);
    let mut results = Vec::new();
    let mut warnings = Vec::new();
    let explicit_one = sources.len() == 1;
    for source in sources {
        match search_one(source, query, limit, backend) {
            Ok(mut items) => results.append(&mut items),
            Err(err) => {
                if explicit_one {
                    return Err(err);
                }
                warnings.push(format!("{}: {}", source.as_str(), err));
            }
        }
    }
    let output = SearchOutput {
        query: query.to_string(),
        results,
        warnings: warnings.clone(),
    };
    if json_output {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Wrench pkg search: \"{}\" ===\n", query);
        if output.results.is_empty() {
            println!("Sin resultados estables.");
        }
        for p in &output.results {
            println!(
                "  [{}] {:<28} {:<14} {}",
                p.source.as_str(),
                p.name,
                p.version,
                p.description
            );
            if let Some(h) = &p.homepage {
                if !h.is_empty() {
                    println!("        {h}");
                }
            }
        }
        for w in &warnings {
            eprintln!("  [aviso] {w}");
        }
    }
    Ok(output)
}

pub fn pkg_info(name: &str, source: Option<&str>, json_output: bool) -> Result<PackageInfo> {
    let (src, info) = infer_package_info(name, source, None)?;
    let resolved = backend::resolve(src, info.format, None);
    if json_output {
        let mut value = serde_json::to_value(&info)?;
        if let Some(obj) = value.as_object_mut() {
            match &resolved {
                Ok(r) => {
                    obj.insert(
                        "backend".into(),
                        serde_json::json!({
                            "backend": r.backend.as_str(),
                            "envId": r.env_id,
                            "envLabel": r.env_label,
                            "detail": r.detail,
                        }),
                    );
                }
                Err(e) => {
                    obj.insert("backend".into(), serde_json::Value::Null);
                    obj.insert("backendError".into(), serde_json::json!(e.to_string()));
                }
            }
        }
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("=== {}:{} ({}) ===", src.as_str(), info.name, info.version);
        println!("Formato: {} · origen: {} · canal: {}", info.format.as_str(), info.origin.as_str(), info.channel);
        println!("Descripción: {}", info.description);
        if let Some(h) = &info.homepage {
            println!("Homepage: {h}");
        }
        match &resolved {
            Ok(r) => println!("Backend en este host: {} — {}", r.summary(), r.detail),
            Err(e) => println!("Backend no disponible en este host: {e}"),
        }
    }
    Ok(info)
}

// ===========================================================================
// pkg install
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PkgInstallOutput {
    pub package: PackageInfo,
    pub backend: String,
    pub environment: Option<EnvironmentRecord>,
    pub planned_steps: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub artifact: Option<String>,
    pub notes: Vec<String>,
    pub dry_run: bool,
    pub installed: bool,
    pub state_file: String,
}

pub fn pkg_install(
    raw_name: &str,
    source: Option<&str>,
    version: Option<&str>,
    backend: Option<&str>,
    dry_run: bool,
    silent: bool,
    json_output: bool,
) -> Result<PkgInstallOutput> {
    let (src, mut info) = infer_package_info(raw_name, source, backend)?;
    let effective_version = version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| info.version.clone());
    if let Some(v) = version {
        if !v.trim().is_empty() {
            info.version = v.trim().to_string();
        }
    }
    if model::version_looks_prerelease(&effective_version) {
        return Err(WrenchError::unstable(format!(
            "{}:{} {}",
            src.as_str(),
            info.name,
            effective_version
        )));
    }
    let req = InstallRequest {
        info: &info,
        version: Some(effective_version.as_str()),
        dry_run,
        silent,
        backend,
    };
    let outcome = runtime::install(&req)?;
    let env = outcome.environment.clone();
    let backend_name = env
        .as_ref()
        .map(|e| e.backend.as_str().to_string())
        .unwrap_or_default();

    let state_file = state::state_path().to_string_lossy().to_string();
    if !dry_run {
        let mut st = state::load_state()?;
        if let Some(env_rec) = &env {
            state::upsert_environment(&mut st, env_rec.clone());
        }
        let key = state::package_key(src, &info.name);
        let existing_deps = st
            .packages
            .get(&key)
            .map(|p| p.dependencies.clone())
            .unwrap_or_default();
        let env_id = env
            .as_ref()
            .map(|e| e.id.clone())
            .unwrap_or_else(|| format!("native:{}", src.as_str()));
        let record = PackageRecord {
            key: key.clone(),
            source: src,
            name: info.name.clone(),
            version: effective_version.clone(),
            format: info.format,
            backend: env.as_ref().map(|e| e.backend).unwrap_or(Backend::Native),
            env_id,
            artifact: outcome.artifact.clone(),
            dependencies: existing_deps,
            recipe_id: None,
            installed_at: now_unix(),
        };
        st.packages.insert(key, record);
        state::save_state(&st)?;
    }

    let output = PkgInstallOutput {
        package: info,
        backend: backend_name,
        environment: env,
        planned_steps: outcome.planned,
        executed: outcome.executed,
        artifact: outcome.artifact,
        notes: outcome.notes,
        dry_run,
        installed: !dry_run,
        state_file,
    };

    if json_output {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "\n=== Wrench {}: {}:{} ({}) ===",
            if dry_run { "plan de instalación" } else { "instalación" },
            output.package.source.as_str(),
            output.package.name,
            output.package.version
        );
        if let Some(env) = &output.environment {
            println!("Entorno: {} ({})", env.id, env.label);
        }
        println!(
            "\nPasos ({}):",
            if dry_run { "DRY-RUN" } else { "EJECUTADOS/PLANIFICADOS" }
        );
        for step in &output.planned_steps {
            let tag = if step.dry_run { "PLAN" } else { "RUN " };
            println!("  [{tag}] {}: {}", step.label, step.display);
        }
        for note in &output.notes {
            println!("  [nota] {note}");
        }
        if output.installed {
            println!("\nEstado guardado en {}", output.state_file);
        } else {
            println!("\nDRY-RUN: no se modificó el sistema ni el estado.");
        }
    }
    Ok(output)
}

// ===========================================================================
// pkg list
// ===========================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvView {
    pub environment: EnvironmentRecord,
    pub packages: Vec<PackageRecord>,
    pub host_dependents: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PkgListOutput {
    pub packages: Vec<PackageRecord>,
    pub environments: Vec<EnvView>,
    pub recipes: Vec<RecipeRecord>,
    pub state_file: String,
}

pub fn pkg_list(json_output: bool) -> Result<PkgListOutput> {
    let st = state::load_state()?;
    let packages: Vec<PackageRecord> = st.packages.values().cloned().collect();
    let mut environments = Vec::new();
    for env in st.environments.values() {
        let pkgs = packages_in_environment(&st, &env.id, None)
            .into_iter()
            .cloned()
            .collect();
        // Paquetes en otros entornos que declaran depender de este entorno/paquetes
        let mut host_dependents = Vec::new();
        for p in st.packages.values() {
            if p.env_id != env.id
                && p.dependencies
                    .iter()
                    .any(|d| d.starts_with(&format!("env:{}", env.id)))
            {
                host_dependents.push(p.key.clone());
            }
        }
        environments.push(EnvView {
            environment: env.clone(),
            packages: pkgs,
            host_dependents,
        });
    }
    let recipes: Vec<RecipeRecord> = st.recipes.values().cloned().collect();
    let output = PkgListOutput {
        packages,
        environments,
        recipes,
        state_file: state::state_path().to_string_lossy().to_string(),
    };
    if json_output {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!("=== Paquetes instalados por Wrench ===\n");
        if output.packages.is_empty() {
            println!("No hay paquetes registrados.");
        }
        for p in &output.packages {
            println!(
                "  {:<28} {:<14} {:<24} [{}] entorno {}",
                p.key,
                p.version,
                p.source.as_str(),
                p.backend.as_str(),
                p.env_id
            );
        }
        if !output.recipes.is_empty() {
            println!("\nRecetas instaladas:");
            for r in &output.recipes {
                println!("  recipe:{} ({}) -> {}", r.id, r.name, r.target_dir);
            }
        }
        println!("\nEntornos:");
        for e in &output.environments {
            println!(
                "  - {} ({}) · paquetes: {} · deps host: {}",
                e.environment.id,
                e.environment.label,
                e.packages.len(),
                e.environment
                    .host_deps
                    .iter()
                    .map(|d| format!("{}[{}]", d.name, d.manager))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    Ok(output)
}

// ===========================================================================
// Desinstalación
// ===========================================================================

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DependentInfo {
    pub key: String,
    pub name: String,
    pub source: SourceId,
    /// `comparte-entorno` | `dependencia-explicita`
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovePackageOutcome {
    pub key: String,
    pub name: String,
    pub source: SourceId,
    pub backend: String,
    pub steps: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveReport {
    pub requested: String,
    pub package: String,
    pub source: SourceId,
    pub environment: String,
    /// `package` | `environment`
    pub mode: String,
    pub dependents: Vec<DependentInfo>,
    pub removed_packages: Vec<String>,
    pub packages: Vec<RemovePackageOutcome>,
    pub steps: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub notes: Vec<String>,
    pub cleanup: Option<runtime::CleanupOutcome>,
    pub dry_run: bool,
    pub state_file: String,
}

fn collect_explicit_dependents(st: &state::State, target_key: &str) -> Vec<DependentInfo> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut stack = vec![target_key.to_ascii_lowercase()];
    while let Some(key) = stack.pop() {
        for p in state::explicit_dependents(st, &key) {
            let lower = p.key.to_ascii_lowercase();
            if seen.insert(lower.clone()) {
                out.push(DependentInfo {
                    key: p.key.clone(),
                    name: p.name.clone(),
                    source: p.source,
                    reason: "dependencia-explicita".to_string(),
                });
                stack.push(lower);
            }
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

fn describe_dependents(dependents: &[DependentInfo]) {
    if dependents.is_empty() {
        println!("  No hay otros paquetes que dependan de este paquete o de su entorno.");
        return;
    }
    println!("  Otros paquetes que dependen de este paquete o de su entorno:");
    for d in dependents {
        println!("    - {} ({} · {})", d.key, d.source.as_str(), d.reason);
    }
}

fn ask_remove_mode(
    target: &PackageRecord,
    env: Option<&EnvironmentRecord>,
    dependents: &[DependentInfo],
    json_output: bool,
) -> bool {
    // En modo JSON nunca se escribe un prompt en stdout; el valor por defecto
    // seguro es desinstalar solo el paquete.
    if json_output {
        return false;
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return false;
    }
    println!("=== Desinstalar {} ({}) ===", target.name, target.key);
    if let Some(e) = env {
        println!("Entorno del paquete: {} — {}", e.id, e.label);
    }
    describe_dependents(dependents);
    println!("\n¿Qué deseas desinstalar?");
    println!("  1) Solo el paquete {} (conserva el entorno y sus dependencias)", target.name);
    println!(
        "  2) Todo el entorno de paquetes '{}' (paquete + dependencias instaladas)",
        target.env_id
    );
    print!("Elige [1 = solo paquete, 2 = todo el entorno] (por defecto 1): ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim(), "2" | "e" | "E" | "entorno" | "todo")
}

pub fn pkg_remove(
    raw_name: &str,
    source: Option<&str>,
    environment_flag: bool,
    package_only_flag: bool,
    force: bool,
    dry_run: bool,
    json_output: bool,
) -> Result<RemoveReport> {
    let st = state::load_state()?;
    let (prefix_source, name) = split_source_prefix(raw_name);
    let explicit_source = match source {
        Some(s) => Some(parse_source_strict(s)?),
        None => prefix_source,
    };
    let matches: Vec<PackageRecord> = state::find_packages(&st, &name, explicit_source)
        .into_iter()
        .cloned()
        .collect();
    if matches.is_empty() {
        return Err(WrenchError::not_found(format!(
            "No hay ningún paquete '{}' registrado como instalado por Wrench. Usa `wrench pkg list`.",
            name
        )));
    }
    if matches.len() > 1 {
        return Err(WrenchError::msg(format!(
            "Hay varios paquetes '{}' instalados de distintas fuentes: {}. Usa --source para elegir uno.",
            name,
            matches
                .iter()
                .map(|p| p.source.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let target = matches[0].clone();
    let target_env = st.environments.get(&target.env_id).cloned();

    // Dependientes: paquetes que comparten entorno + dependientes explícitos.
    let mut dependents: Vec<DependentInfo> = Vec::new();
    let env_mates: Vec<PackageRecord> = state::packages_in_environment(&st, &target.env_id, Some(&target.key))
        .into_iter()
        .cloned()
        .collect();
    for p in &env_mates {
        dependents.push(DependentInfo {
            key: p.key.clone(),
            name: p.name.clone(),
            source: p.source,
            reason: "comparte-entorno".to_string(),
        });
    }
    let mut explicit_deps = collect_explicit_dependents(&st, &target.key);
    for d in explicit_deps.drain(..) {
        if !dependents.iter().any(|x| x.key.eq_ignore_ascii_case(&d.key)) {
            dependents.push(d);
        }
    }
    dependents.sort_by(|a, b| a.key.cmp(&b.key));

    // Determinar modo (solo paquete vs todo el entorno)
    let mode_env = if environment_flag {
        true
    } else if package_only_flag {
        false
    } else {
        ask_remove_mode(&target, target_env.as_ref(), &dependents, json_output)
    };

    // Si se eligió todo el entorno y hay dependientes, se avisa y se pide
    // confirmación explícita en TTY; en modo no interactivo se exige --force.
    let mut allow_dependents = force;
    if mode_env && !dependents.is_empty() && !force {
        let interactive = !json_output
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal();
        if interactive {
            println!(
                "\nEl entorno '{}' tiene {} paquete(s) dependiente(s):",
                target.env_id,
                dependents.len()
            );
            describe_dependents(&dependents);
            print!(
                "\nSi desinstalas todo el entorno también se eliminarán esos paquetes. ¿Continuar? [s/N]: "
            );
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            if matches!(line.trim().to_ascii_lowercase().as_str(), "s" | "si" | "sí" | "y" | "yes") {
                allow_dependents = true;
            } else {
                return Err(WrenchError::msg(
                    "Desinstalación cancelada. No se modificó el sistema ni el estado.",
                ));
            }
        } else {
            if !json_output {
                println!(
                    "\nNo se desinstaló nada. El entorno '{}' tiene paquetes dependientes:",
                    target.env_id
                );
                describe_dependents(&dependents);
            }
            return Err(WrenchError::msg(format!(
                "El entorno '{}' tiene {} paquete(s) dependiente(s): {}. Usa --environment --force para eliminarlos, o --package-only para quitar solo '{}'.",
                target.env_id,
                dependents.len(),
                dependents
                    .iter()
                    .map(|d| d.key.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                target.name
            )));
        }
    }

    // Conjunto de claves a eliminar
    let mut removal_keys: Vec<String> = vec![target.key.clone()];
    if mode_env {
        for p in &env_mates {
            if !removal_keys.iter().any(|k| k.eq_ignore_ascii_case(&p.key)) {
                removal_keys.push(p.key.clone());
            }
        }
        if allow_dependents {
            // Añadir dependientes explícitos recursivos
            let mut stack: Vec<String> = removal_keys.clone();
            while let Some(k) = stack.pop() {
                for d in collect_explicit_dependents(&st, &k) {
                    if !removal_keys.iter().any(|x| x.eq_ignore_ascii_case(&d.key)) {
                        removal_keys.push(d.key.clone());
                        stack.push(d.key.clone());
                    }
                }
            }
        }
    }

    let removal_records: Vec<PackageRecord> = removal_keys
        .iter()
        .filter_map(|k| st.packages.get(k).cloned())
        .collect();

    let mut package_outcomes: Vec<RemovePackageOutcome> = Vec::new();
    let mut all_steps: Vec<PlannedStep> = Vec::new();
    let mut all_executed: Vec<String> = Vec::new();
    let mut all_notes: Vec<String> = Vec::new();
    if !mode_env && !dependents.is_empty() {
        all_notes.push(format!(
            "{} solo '{}'. Siguen registrados {} paquete(s) que dependen de él o comparten su entorno ({}).",
            if dry_run {
                "Se desinstalaría"
            } else {
                "Se desinstaló"
            },
            target.key,
            dependents.len(),
            dependents
                .iter()
                .map(|d| d.key.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    for rec in &removal_records {
        let env_ref = st.environments.get(&rec.env_id);
        if !json_output {
            println!(
                "\n{} {} ({}) vía {}...",
                if dry_run { "[PLAN]" } else { "[RUN ]" },
                rec.key,
                rec.version,
                rec.backend.as_str()
            );
        }
        let out = runtime::remove_package(rec, env_ref, dry_run)?;
        for step in &out.planned {
            if !json_output {
                let tag = if dry_run { "PLAN" } else { "OK  " };
                println!("  [{tag}] {}: {}", step.label, step.display);
            }
        }
        for n in &out.notes {
            if !json_output {
                println!("  [nota] {n}");
            }
        }
        all_steps.extend(out.planned.iter().cloned());
        all_executed.extend(out.executed.iter().cloned());
        all_notes.extend(out.notes.iter().cloned());
        package_outcomes.push(RemovePackageOutcome {
            key: rec.key.clone(),
            name: rec.name.clone(),
            source: rec.source,
            backend: rec.backend.as_str().to_string(),
            steps: out.planned,
            executed: out.executed,
            notes: out.notes,
        });
    }

    // Limpieza de entornos: el del paquete y, si se arrastraron dependientes
    // explícitos en otros entornos, también esos cuando quedan vacíos.
    let mut cleanup: Option<runtime::CleanupOutcome> = None;
    let mut cleaned_env_ids: Vec<String> = Vec::new();
    if mode_env {
        let mut env_ids: BTreeSet<String> = BTreeSet::new();
        env_ids.insert(target.env_id.clone());
        for rec in &removal_records {
            env_ids.insert(rec.env_id.clone());
        }
        let removed_set: BTreeSet<String> = removal_keys
            .iter()
            .map(|k| k.to_ascii_lowercase())
            .collect();
        let mut envs_to_clean: Vec<EnvironmentRecord> = Vec::new();
        for env_id in env_ids {
            let remaining = st
                .packages
                .values()
                .filter(|p| p.env_id == env_id)
                .filter(|p| !removed_set.contains(&p.key.to_ascii_lowercase()))
                .count();
            if remaining > 0 {
                all_notes.push(format!(
                    "Quedan {} paquete(s) en el entorno {} que no estaban en el conjunto de eliminación; no se limpió ese entorno.",
                    remaining, env_id
                ));
                continue;
            }
            if let Some(env) = st.environments.get(&env_id) {
                envs_to_clean.push(env.clone());
            } else {
                cleaned_env_ids.push(env_id);
            }
        }
        // Para decidir si una dependencia del host sigue en uso, ignorar los
        // entornos que también se están eliminando en esta misma operación.
        let mut state_for_cleanup = st.clone();
        for env in &envs_to_clean {
            state_for_cleanup.environments.remove(&env.id);
        }
        let mut merged = runtime::CleanupOutcome::default();
        for env in &envs_to_clean {
            let cl = runtime::cleanup_environment(env, &state_for_cleanup, dry_run)?;
            for n in &cl.notes {
                if !json_output {
                    println!("  [nota] {n}");
                }
            }
            for step in &cl.planned {
                if !json_output {
                    let tag = if dry_run { "PLAN" } else { "OK  " };
                    println!("  [{tag}] {}: {}", step.label, step.display);
                }
            }
            merged.planned.extend(cl.planned.iter().cloned());
            merged.executed.extend(cl.executed.iter().cloned());
            merged.notes.extend(cl.notes.iter().cloned());
            merged.environment_removed |= cl.environment_removed;
            cleaned_env_ids.push(env.id.clone());
        }
        if !merged.planned.is_empty()
            || !merged.executed.is_empty()
            || !merged.notes.is_empty()
            || !cleaned_env_ids.is_empty()
        {
            all_steps.extend(merged.planned.iter().cloned());
            all_executed.extend(merged.executed.iter().cloned());
            all_notes.extend(merged.notes.iter().cloned());
            cleanup = Some(merged);
        }
    } else if target_env.is_some() {
        all_notes.push(format!(
            "Se conserva el entorno '{}' y sus dependencias; usa `--environment` para eliminarlo por completo.",
            target.env_id
        ));
    }

    let state_file = state::state_path().to_string_lossy().to_string();
    if !dry_run {
        let mut st2 = state::load_state()?;
        for k in &removal_keys {
            st2.packages.remove(k);
        }
        for env_id in &cleaned_env_ids {
            let empty = !st2.packages.values().any(|p| p.env_id == *env_id);
            if empty {
                st2.environments.remove(env_id);
            }
        }
        state::save_state(&st2)?;
    }

    let report = RemoveReport {
        requested: raw_name.to_string(),
        package: target.name.clone(),
        source: target.source,
        environment: target.env_id.clone(),
        mode: if mode_env { "environment" } else { "package" }.to_string(),
        dependents,
        removed_packages: removal_keys,
        packages: package_outcomes,
        steps: all_steps,
        executed: all_executed,
        notes: all_notes,
        cleanup,
        dry_run,
        state_file,
    };

    if json_output {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "\n=== Resumen de desinstalación ({}) ===",
            if dry_run { "DRY-RUN" } else { "REAL" }
        );
        println!(
            "Modo: {} · paquetes {}: {}",
            if mode_env {
                "todo el entorno"
            } else {
                "solo paquete"
            },
            if dry_run { "a eliminar" } else { "eliminados" },
            report.removed_packages.join(", ")
        );
        if !report.notes.is_empty() {
            println!("Notas:");
            for n in &report.notes {
                println!("  - {n}");
            }
        }
        if report.dry_run {
            println!("\nDRY-RUN: no se modificó el sistema ni el estado.");
        } else {
            println!("\nEstado actualizado en {}", report.state_file);
        }
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// Desinstalación de recetas
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeRemoveReport {
    pub target: String,
    pub removed: bool,
    pub deleted_dirs: Vec<String>,
    pub notes: Vec<String>,
    pub dry_run: bool,
    pub state_file: String,
}

pub fn remove_recipe(target: &str, dry_run: bool, json_output: bool) -> Result<RecipeRemoveReport> {
    let mut st = state::load_state()?;
    let key = format!("recipe:{}", target.trim().to_lowercase());
    let record = st
        .recipes
        .get(&key)
        .cloned()
        .or_else(|| {
            st.recipes
                .values()
                .find(|r| r.id.eq_ignore_ascii_case(target.trim()))
                .cloned()
        })
        .ok_or_else(|| {
            WrenchError::not_found(format!(
                "No hay receta '{}' instalada por Wrench. Usa `wrench pkg list`.",
                target
            ))
        })?;
    let mut deleted_dirs = Vec::new();
    let mut notes = Vec::new();
    let mut planned = Vec::new();
    for dir in &record.created_dirs {
        let p = std::path::Path::new(dir);
        if p.exists() {
            planned.push(PlannedStep {
                label: format!("Eliminar directorio de la receta {}", record.id),
                command: format!("rm -rf {}", util::quote_arg(dir)),
                display: format!("rm -rf {}", util::quote_arg(dir)),
                dry_run,
            });
            if !dry_run {
                if let Err(e) = state::remove_dir_if_exists(p) {
                    notes.push(format!("No se pudo eliminar {}: {e}", p.display()));
                } else {
                    deleted_dirs.push(dir.clone());
                }
            } else {
                deleted_dirs.push(dir.clone());
            }
        } else {
            notes.push(format!("El directorio {} ya no existía.", p.display()));
        }
    }
    notes.push(
        "Las dependencias de herramientas (git, node, php, etc.) no se desinstalan automáticamente al quitar una receta; quedan bajo tu control."
            .to_string(),
    );
    let state_file = state::state_path().to_string_lossy().to_string();
    if !dry_run {
        st.recipes.remove(&key);
        if !st.recipes.contains_key(&key) {
            // por si se encontró por id sin prefijo exacto
            let found_key = st
                .recipes
                .iter()
                .find(|(_, r)| r.id.eq_ignore_ascii_case(&record.id))
                .map(|(k, _)| k.clone());
            if let Some(fk) = found_key {
                st.recipes.remove(&fk);
            }
        }
        state::save_state(&st)?;
    }
    let report = RecipeRemoveReport {
        target: record.id.clone(),
        removed: !dry_run,
        deleted_dirs,
        notes,
        dry_run,
        state_file,
    };
    if json_output {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "=== Desinstalar receta {} ({}) ===",
            record.id,
            if dry_run { "DRY-RUN" } else { "REAL" }
        );
        for step in &planned {
            println!("  [PLAN] {}: {}", step.label, step.display);
        }
        for n in &report.notes {
            println!("  [nota] {n}");
        }
        if !dry_run {
            println!("Receta eliminada del estado: {}", report.state_file);
        }
    }
    Ok(report)
}

/// Comando de nivel superior `wrench remove`: intenta paquete registrado y si
/// no existe, intenta receta instalada.
pub fn remove_top_level(
    raw_name: &str,
    source: Option<&str>,
    environment_flag: bool,
    package_only_flag: bool,
    force: bool,
    dry_run: bool,
    json_output: bool,
) -> Result<()> {
    let st = state::load_state()?;
    let (prefix_source, name) = split_source_prefix(raw_name);
    let explicit_source = match source {
        Some(s) => Some(parse_source_strict(s)?),
        None => prefix_source,
    };
    if !state::find_packages(&st, &name, explicit_source).is_empty() {
        pkg_remove(
            raw_name,
            source,
            environment_flag,
            package_only_flag,
            force,
            dry_run,
            json_output,
        )?;
        return Ok(());
    }
    if st.recipes.contains_key(&format!("recipe:{}", name.to_ascii_lowercase()))
        || st
            .recipes
            .values()
            .any(|r| r.id.eq_ignore_ascii_case(&name))
    {
        remove_recipe(&name, dry_run, json_output)?;
        return Ok(());
    }
    Err(WrenchError::not_found(format!(
        "No se encontró '{}' como paquete ni receta instalada. Usa `wrench pkg list`.",
        raw_name
    )))
}

// ===========================================================================
// pkg exec
// ===========================================================================

pub fn pkg_exec(
    source: &str,
    backend: Option<&str>,
    command: &[String],
    json_output: bool,
) -> Result<()> {
    let src = parse_source_strict(source)?;
    if command.is_empty() {
        return Err(WrenchError::msg(
            "Debes indicar un comando tras `--`, p. ej. `wrench pkg exec apt -- apt-cache search git`",
        ));
    }
    if json_output {
        // En modo JSON solo informamos el comando planificado; la salida del comando va a stderr/stdout
        eprintln!(
            "[wrench] ejecutando en backend de {}: {}",
            src.as_str(),
            command.join(" ")
        );
    }
    runtime::exec_in_backend(src, backend, command)
}

pub fn pkg_update(
    source_arg: Option<&str>,
    backend: Option<&str>,
    dry_run: bool,
    json_output: bool,
) -> Result<()> {
    let sources = parse_source_list(source_arg)?;
    let explicit_one = sources.len() == 1;
    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut executed: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for src in sources {
        match runtime::run_refresh(src, backend, dry_run) {
            Ok(out) => {
                steps.extend(out.planned);
                executed.extend(out.executed);
                notes.extend(out.notes);
            }
            Err(err) => {
                if explicit_one {
                    return Err(err);
                }
                warnings.push(format!("{}: {}", src.as_str(), err));
            }
        }
    }
    if json_output {
        let value = serde_json::json!({
            "dryRun": dry_run,
            "steps": steps,
            "executed": executed,
            "notes": notes,
            "warnings": warnings,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "\n=== Wrench pkg update ({}) ===",
            if dry_run { "DRY-RUN" } else { "REAL" }
        );
        for s in &steps {
            let tag = if dry_run { "PLAN" } else { "RUN " };
            println!("  [{tag}] {}: {}", s.label, s.display);
        }
        for n in &notes {
            println!("  [nota] {n}");
        }
        for w in &warnings {
            eprintln!("  [aviso] {w}");
        }
        if steps.is_empty() && warnings.is_empty() {
            println!("No había nada que actualizar.");
        }
    }
    Ok(())
}

pub fn pkg_exec_json_error(message: &str, json_output: bool) -> Result<()> {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": false,
                "error": message
            }))?
        );
        Ok(())
    } else {
        Err(WrenchError::msg(message.to_string()))
    }
}

#[allow(dead_code)]
fn _keep_imports_used() {
    let _ = casks_alias();
    let _ = stack_example();
    let _: Option<PreflightReport> = None;
}

#[allow(dead_code)]
fn casks_alias() -> Option<cask::CaskSummary> {
    None
}

#[allow(dead_code)]
fn stack_example() -> Option<NostalgiaStackId> {
    None
}
