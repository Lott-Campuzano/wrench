#[cfg(unix)]
use std::collections::BTreeSet;
use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, WrenchError};
use crate::paths;
use crate::runtime;
use crate::state::{self, now_unix, State};
#[cfg(windows)]
use crate::util;

pub const PATH_BLOCK_BEGIN: &str = "# >>> wrench installer >>>";
pub const PATH_BLOCK_END: &str = "# <<< wrench installer <<<";
const MANIFEST_FILE: &str = "install.json";

fn default_schema() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstallManifest {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub installed_at: u64,
    #[serde(default)]
    pub install_dir: String,
    #[serde(default)]
    pub binary_path: String,
    #[serde(default)]
    pub created_rc_files: Vec<String>,
    #[serde(default)]
    pub path_modified: bool,
    /// Indica si Wrench creó el directorio de instalación (para eliminarlo al desinstalar).
    #[serde(default)]
    pub created_install_dir: bool,
}

pub fn manifest_path() -> PathBuf {
    paths::data_root().join(MANIFEST_FILE)
}

pub fn load_manifest() -> Option<InstallManifest> {
    let path = manifest_path();
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_manifest(manifest: &InstallManifest) -> Result<()> {
    let path = manifest_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(manifest)?;
    fs::write(&path, body)?;
    Ok(())
}

pub fn binary_filename() -> &'static str {
    if cfg!(windows) {
        "wrench.exe"
    } else {
        "wrench"
    }
}

pub fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| paths::home_dir().join("AppData").join("Local"));
        base.join("Programs").join("wrench")
    }
    #[cfg(not(windows))]
    {
        paths::home_dir().join(".local").join("bin")
    }
}

pub fn resolve_install_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        if !dir.as_os_str().is_empty() {
            return dir.to_path_buf();
        }
    }
    if let Ok(dir) = std::env::var("WRENCH_INSTALL_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_install_dir()
}

fn sh_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn marker_block(dir: &str, fish: bool) -> String {
    if fish {
        format!(
            "\n{PATH_BLOCK_BEGIN}\nfish_add_path {}\n{PATH_BLOCK_END}\n",
            sh_single_quote(dir)
        )
    } else {
        format!(
            "\n{PATH_BLOCK_BEGIN}\nexport PATH={}:\"$PATH\"\n{PATH_BLOCK_END}\n",
            sh_single_quote(dir)
        )
    }
}

/// Quita todos los bloques delimitados por los marcadores del instalador.
/// Devuelve el contenido resultante y cuántos bloques se quitaron.
pub fn strip_marker_blocks(content: &str) -> (String, usize) {
    let mut out = String::new();
    let mut in_block = false;
    let mut removed = 0usize;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if in_block {
            if trimmed == PATH_BLOCK_END {
                in_block = false;
            }
            continue;
        }
        if trimmed == PATH_BLOCK_BEGIN {
            in_block = true;
            removed += 1;
            continue;
        }
        out.push_str(line);
    }
    (out, removed)
}

#[cfg(unix)]
fn add_path_block(path: &Path, block: &str) -> Result<(bool, bool)> {
    let existed = path.exists();
    let content = if existed {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    let (mut rest, _) = strip_marker_blocks(&content);
    if !rest.is_empty() && !rest.ends_with('\n') {
        rest.push('\n');
    }
    rest.push_str(block);
    if existed && rest == content {
        return Ok((false, false));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, rest)?;
    Ok((true, !existed))
}

#[cfg(unix)]
fn remove_path_block(path: &Path) -> Result<(bool, bool)> {
    if !path.is_file() {
        return Ok((false, false));
    }
    let content = fs::read_to_string(path)?;
    let (rest, removed) = strip_marker_blocks(&content);
    if removed == 0 {
        return Ok((false, content.trim().is_empty()));
    }
    fs::write(path, &rest)?;
    Ok((true, rest.trim().is_empty()))
}

#[cfg(unix)]
fn unix_install_path(dir: &Path, previous_created: &[String]) -> Result<(Vec<String>, Vec<String>, bool)> {
    let home = paths::home_dir();
    let dir_str = dir.to_string_lossy().to_string();
    let shell = std::env::var("SHELL").unwrap_or_default();
    let shell_name = Path::new(&shell)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let bashrc = home.join(".bashrc");
    let zshrc = home.join(".zshrc");
    let profile = home.join(".profile");
    let fish_rc = home.join(".config").join("fish").join("config.fish");

    let mut targets: Vec<(PathBuf, bool)> = Vec::new();
    match shell_name.as_str() {
        "bash" => {
            targets.push((bashrc, false));
            targets.push((profile, false));
        }
        "zsh" => {
            targets.push((zshrc, false));
            targets.push((profile, false));
        }
        "fish" => {
            let fish_dir = home.join(".config").join("fish");
            if fish_dir.is_dir() {
                targets.push((fish_rc, true));
            } else {
                targets.push((profile, false));
            }
        }
        _ => {
            if bashrc.is_file() {
                targets.push((bashrc, false));
            }
            if zshrc.is_file() {
                targets.push((zshrc, false));
            }
            targets.push((profile, false));
        }
    }

    let mut touched = Vec::new();
    let mut created: Vec<String> = previous_created.to_vec();
    let mut changed = false;
    for (path, fish) in targets {
        let block = marker_block(&dir_str, fish);
        let (did_change, was_created) = add_path_block(&path, &block)?;
        if did_change {
            changed = true;
        }
        let text = path.to_string_lossy().to_string();
        if !touched.contains(&text) {
            touched.push(text.clone());
        }
        if was_created && !created.contains(&text) {
            created.push(text);
        }
    }
    Ok((touched, created, changed))
}

#[cfg(unix)]
fn unix_uninstall_path(manifest: Option<&InstallManifest>, dry_run: bool) -> Result<Vec<String>> {
    let home = paths::home_dir();
    let mut targets = vec![
        home.join(".bashrc"),
        home.join(".zshrc"),
        home.join(".profile"),
        home.join(".bash_profile"),
        home.join(".config").join("fish").join("config.fish"),
    ];
    if let Some(m) = manifest {
        for raw in &m.created_rc_files {
            let p = PathBuf::from(raw);
            if !targets.contains(&p) {
                targets.push(p);
            }
        }
    }
    let created: BTreeSet<String> = manifest
        .map(|m| m.created_rc_files.iter().cloned().collect())
        .unwrap_or_default();
    let mut touched = Vec::new();
    for path in targets {
        if !path.is_file() {
            continue;
        }
        let text = path.to_string_lossy().to_string();
        if dry_run {
            let content = fs::read_to_string(&path)?;
            if strip_marker_blocks(&content).1 > 0 {
                touched.push(text);
            }
            continue;
        }
        let (changed, empty) = remove_path_block(&path)?;
        if empty && created.contains(&text) {
            fs::remove_file(&path)?;
            touched.push(format!("{text} (eliminado)"));
        } else if changed {
            touched.push(text);
        }
    }
    Ok(touched)
}

#[cfg(windows)]
fn ps_user_path() -> Result<String> {
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Environment]::GetEnvironmentVariable('Path','User')";
    let cmd = util::SourceCommand::new(
        "powershell.exe",
        vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            script.into(),
        ],
    );
    util::capture_command(&cmd)
}

#[cfg(windows)]
fn ps_set_user_path(value: &str) -> Result<()> {
    let script = "[Environment]::SetEnvironmentVariable('Path', $env:WRENCH_NEW_USER_PATH, 'User')";
    let cmd = util::SourceCommand::new(
        "powershell.exe",
        vec![
            "-NoLogo".into(),
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            script.into(),
        ],
    )
    .with_env("WRENCH_NEW_USER_PATH", value);
    util::capture_command(&cmd)?;
    Ok(())
}

#[cfg(windows)]
fn norm_win_dir(path: &str) -> String {
    path.trim()
        .trim_matches('"')
        .trim_end_matches(&['\\', '/'][..])
        .to_ascii_lowercase()
}

#[cfg(windows)]
fn windows_install_path(dir: &Path) -> Result<bool> {
    let current = ps_user_path()?;
    let target = dir.to_string_lossy().to_string();
    let norm_target = norm_win_dir(&target);
    let parts: Vec<String> = current
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.iter().any(|p| norm_win_dir(p) == norm_target) {
        return Ok(false);
    }
    let mut new_parts = parts;
    new_parts.push(target);
    ps_set_user_path(&new_parts.join(";"))?;
    Ok(true)
}

#[cfg(windows)]
fn windows_uninstall_path(dir: &Path, dry_run: bool) -> Result<bool> {
    let current = ps_user_path()?;
    let norm_target = norm_win_dir(&dir.to_string_lossy());
    let parts: Vec<&str> = current
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .collect();
    let kept: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|p| norm_win_dir(p) != norm_target)
        .collect();
    if kept.len() == parts.len() {
        return Ok(false);
    }
    if !dry_run {
        ps_set_user_path(&kept.join(";"))?;
    }
    Ok(true)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    pub version: String,
    pub install_dir: String,
    pub binary_path: String,
    pub source: String,
    pub path_updated: bool,
    pub path_files: Vec<String>,
    pub manifest_path: String,
    pub verified: bool,
    pub version_output: String,
    pub dry_run: bool,
    pub notes: Vec<String>,
}

fn verify_installed(binary_path: &Path) -> Result<String> {
    let out = std::process::Command::new(binary_path)
        .arg("--version")
        .output()
        .map_err(|e| {
            WrenchError::msg(format!(
                "No se pudo ejecutar el Wrench instalado en {}: {e}",
                binary_path.display()
            ))
        })?;
    if !out.status.success() {
        return Err(WrenchError::msg(format!(
            "El Wrench instalado falló al ejecutar --version (código {}): {}",
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let list = std::process::Command::new(binary_path)
        .args(["list", "--json"])
        .output()
        .map_err(|e| {
            WrenchError::msg(format!(
                "No se pudo ejecutar `wrench list --json` en {}: {e}",
                binary_path.display()
            ))
        })?;
    if !list.status.success() {
        return Err(WrenchError::msg(format!(
            "El Wrench instalado no pudo cargar su registry embebido: {}",
            String::from_utf8_lossy(&list.stderr).trim()
        )));
    }
    Ok(version)
}

/// Instala el binario de Wrench (ya sea embebido, local o descargado) y deja
/// configurado el PATH y el manifiesto de instalación para poder desinstalar
/// después sin dejar rastro.
pub fn install_wrench(
    bytes: &[u8],
    source_label: &str,
    explicit_dir: Option<&Path>,
    dry_run: bool,
) -> Result<InstallReport> {
    if bytes.is_empty() {
        return Err(WrenchError::msg(
            "El binario de Wrench a instalar está vacío.",
        ));
    }
    let install_dir = resolve_install_dir(explicit_dir);
    let binary_path = install_dir.join(binary_filename());
    let previous_manifest = load_manifest();
    #[cfg(unix)]
    let previous_created = previous_manifest
        .as_ref()
        .map(|m| m.created_rc_files.clone())
        .unwrap_or_default();
    let created_install_dir = previous_manifest
        .as_ref()
        .map(|m| m.created_install_dir)
        .unwrap_or(false)
        || !install_dir.exists();

    let mut report = InstallReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        install_dir: install_dir.to_string_lossy().to_string(),
        binary_path: binary_path.to_string_lossy().to_string(),
        source: source_label.to_string(),
        path_updated: false,
        path_files: Vec::new(),
        manifest_path: manifest_path().to_string_lossy().to_string(),
        verified: false,
        version_output: String::new(),
        dry_run,
        notes: Vec::new(),
    };

    if dry_run {
        report.notes.push(format!(
            "DRY-RUN: se copiaría el binario a {} y se actualizaría el PATH.",
            binary_path.display()
        ));
        return Ok(report);
    }

    fs::create_dir_all(&install_dir)?;
    let tmp = install_dir.join(format!(".wrench-install-{}.tmp", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| {
        WrenchError::msg(format!(
            "No se pudo escribir el binario temporal {}: {e}",
            tmp.display()
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
    }
    if let Err(e) = fs::rename(&tmp, &binary_path) {
        let retry = if binary_path.exists() {
            fs::remove_file(&binary_path).and_then(|_| fs::rename(&tmp, &binary_path))
        } else {
            Err(e)
        };
        if let Err(err) = retry {
            let _ = fs::remove_file(&tmp);
            return Err(WrenchError::msg(format!(
                "No se pudo instalar el binario en {}: {err}. Si Wrench está en ejecución, ciérralo y reintenta.",
                binary_path.display()
            )));
        }
    }

    #[cfg(windows)]
    let created_rc_files = {
        let changed = windows_install_path(&install_dir)?;
        report.path_updated = changed;
        report.path_files.push(install_dir.to_string_lossy().to_string());
        Vec::new()
    };
    #[cfg(unix)]
    let created_rc_files = {
        let (touched, created, changed) = unix_install_path(&install_dir, &previous_created)?;
        report.path_updated = changed;
        report.path_files = touched;
        created
    };
    #[cfg(not(any(windows, unix)))]
    let created_rc_files: Vec<String> = {
        report.notes.push(
            "Este sistema operativo no tiene integración automática de PATH; agrega el directorio de instalación manualmente.".into(),
        );
        Vec::new()
    };

    let manifest = InstallManifest {
        schema_version: 1,
        version: env!("CARGO_PKG_VERSION").to_string(),
        installed_at: now_unix(),
        install_dir: install_dir.to_string_lossy().to_string(),
        binary_path: binary_path.to_string_lossy().to_string(),
        created_rc_files,
        path_modified: report.path_updated,
        created_install_dir,
    };
    save_manifest(&manifest)?;

    let version_output = verify_installed(&binary_path)?;
    report.verified = true;
    report.version_output = version_output;
    if report.path_updated {
        report.notes.push(
            "Abre una terminal nueva (o recarga tu perfil) para usar `wrench` desde el PATH.".into(),
        );
    }
    report
        .notes
        .push("Para desinstalar Wrench sin dejar rastro: `wrench self uninstall`.".into());
    Ok(report)
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    pub dry_run: bool,
    pub install_dir: String,
    pub binary_path: String,
    pub binary_removed: bool,
    pub binary_note: String,
    pub packages_removed: Vec<String>,
    pub environments_cleaned: Vec<String>,
    pub recipe_dirs_removed: Vec<String>,
    pub path_files_cleaned: Vec<String>,
    pub path_updated: bool,
    pub state_file: String,
    pub state_file_removed: bool,
    pub data_root: String,
    pub data_root_removed: bool,
    pub cache_root: String,
    pub cache_root_removed: bool,
    pub steps: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UninstallOptions {
    pub yes: bool,
    pub dry_run: bool,
    pub json_output: bool,
    pub from_installer: bool,
    pub install_dir_override: Option<PathBuf>,
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(x), Ok(y)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        if cfg!(windows) {
            return x.to_string_lossy().eq_ignore_ascii_case(&y.to_string_lossy());
        }
        return x == y;
    }
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

#[cfg(windows)]
fn ps_literal(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

#[cfg(windows)]
fn schedule_windows_self_delete(exe: &Path, dir: &Path, remove_dir: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "$exe = {exe}; $dir = {dir}; $removeDir = ${remove}\n\
         for ($i = 0; $i -lt 240; $i++) {{ if (-not (Test-Path -LiteralPath $exe)) {{ break }}; try {{ Remove-Item -LiteralPath $exe -Force -ErrorAction Stop; break }} catch {{ Start-Sleep -Milliseconds 200 }} }}\n\
         if ($removeDir) {{ for ($i = 0; $i -lt 40; $i++) {{ try {{ if (Test-Path -LiteralPath $dir) {{ [IO.Directory]::Delete($dir) }}; break }} catch {{ Start-Sleep -Milliseconds 100 }} }} }}",
        exe = ps_literal(exe),
        dir = ps_literal(dir),
        remove = if remove_dir { "true" } else { "false" },
    );
    std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(util::CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            WrenchError::msg(format!(
                "No se pudo programar la eliminación de {}: {e}",
                exe.display()
            ))
        })
}

fn remove_tree_root(root: &Path, dry_run: bool, label: &str) -> (bool, Option<String>) {
    if !root.exists() {
        return (false, None);
    }
    let home = paths::home_dir();
    if root == home || root.parent().is_none() || root == Path::new("/") {
        return (
            false,
            Some(format!(
                "Se omitió la eliminación de la raíz {label} '{}' por seguridad.",
                root.display()
            )),
        );
    }
    if dry_run {
        return (true, None);
    }
    match fs::remove_dir_all(root) {
        Ok(_) => (true, None),
        Err(e) => (
            false,
            Some(format!(
                "No se pudo eliminar la raíz {label} '{}': {e}",
                root.display()
            )),
        ),
    }
}

fn cleanup_install_dir(
    install_dir: &Path,
    created_install_dir: bool,
    report: &mut UninstallReport,
    dry_run: bool,
) {
    if !created_install_dir || !install_dir.is_dir() {
        return;
    }
    if dry_run {
        report.steps.push(format!(
            "PLAN eliminar directorio de instalación {}",
            install_dir.display()
        ));
        return;
    }
    match fs::remove_dir(install_dir) {
        Ok(_) => report.steps.push(format!(
            "Eliminar directorio de instalación {}",
            install_dir.display()
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => report.warnings.push(format!(
            "No se pudo eliminar el directorio de instalación {} (puede contener otros archivos): {e}",
            install_dir.display()
        )),
    }
}

fn perform_uninstall(
    opts: &UninstallOptions,
    manifest: Option<&InstallManifest>,
) -> UninstallReport {
    let install_dir = if let Some(dir) = &opts.install_dir_override {
        dir.clone()
    } else if let Some(m) = manifest {
        if !m.install_dir.trim().is_empty() {
            PathBuf::from(&m.install_dir)
        } else {
            resolve_install_dir(None)
        }
    } else {
        resolve_install_dir(None)
    };
    let binary_path = if opts.install_dir_override.is_none() {
        manifest
            .and_then(|m| {
                if m.binary_path.trim().is_empty() {
                    None
                } else {
                    Some(PathBuf::from(&m.binary_path))
                }
            })
            .unwrap_or_else(|| install_dir.join(binary_filename()))
    } else {
        install_dir.join(binary_filename())
    };

    let data_root = paths::data_root();
    let cache_root = paths::cache_root();
    let state_file = state::state_path();
    let dry_run = opts.dry_run;

    let mut report = UninstallReport {
        dry_run,
        install_dir: install_dir.to_string_lossy().to_string(),
        binary_path: binary_path.to_string_lossy().to_string(),
        state_file: state_file.to_string_lossy().to_string(),
        data_root: data_root.to_string_lossy().to_string(),
        cache_root: cache_root.to_string_lossy().to_string(),
        ..Default::default()
    };

    let st = match state::load_state() {
        Ok(s) => s,
        Err(e) => {
            report
                .warnings
                .push(format!("No se pudo leer el estado de Wrench: {e}"));
            State::default()
        }
    };

    // 1. Paquetes registrados.
    for rec in st.packages.values() {
        let env_ref = st.environments.get(&rec.env_id);
        match runtime::remove_package(rec, env_ref, dry_run) {
            Ok(out) => {
                report.packages_removed.push(rec.key.clone());
                for step in &out.planned {
                    report.steps.push(format!(
                        "{} desinstalar {}: {}",
                        if dry_run { "PLAN" } else { "OK  " },
                        rec.key,
                        step.label
                    ));
                }
                for note in &out.notes {
                    report.steps.push(format!("  nota: {note}"));
                }
            }
            Err(e) => report.warnings.push(format!(
                "No se pudo desinstalar el paquete {}: {e}",
                rec.key
            )),
        }
    }

    // 2. Entornos (prefijos Wine/Proton, contenedores, dependencias del host, etc.).
    // Se usa un estado vacío porque se está retirando Wrench por completo.
    let empty_state = State::default();
    for env in st.environments.values() {
        match runtime::cleanup_environment(env, &empty_state, dry_run) {
            Ok(out) => {
                report.environments_cleaned.push(env.id.clone());
                for step in &out.planned {
                    report.steps.push(format!(
                        "{} limpiar entorno {}: {}",
                        if dry_run { "PLAN" } else { "OK  " },
                        env.id,
                        step.label
                    ));
                }
                for note in &out.notes {
                    report.steps.push(format!("  nota: {note}"));
                }
            }
            Err(e) => report.warnings.push(format!(
                "No se pudo limpiar el entorno {}: {e}",
                env.id
            )),
        }
    }

    // 3. Directorios creados por recetas instaladas por Wrench.
    for rec in st.recipes.values() {
        for dir in &rec.created_dirs {
            let path = Path::new(dir);
            if !path.exists() {
                continue;
            }
            if dry_run {
                report.recipe_dirs_removed.push(dir.clone());
                report
                    .steps
                    .push(format!("PLAN eliminar directorio de receta {}", path.display()));
            } else {
                match state::remove_dir_if_exists(path) {
                    Ok(true) => {
                        report.recipe_dirs_removed.push(dir.clone());
                        report
                            .steps
                            .push(format!("Eliminar directorio de receta {}", path.display()));
                    }
                    Ok(false) => {}
                    Err(e) => report.warnings.push(format!(
                        "No se pudo eliminar el directorio de receta {}: {e}",
                        path.display()
                    )),
                }
            }
        }
    }

    // 4. Entradas del PATH.
    #[cfg(windows)]
    match windows_uninstall_path(&install_dir, dry_run) {
        Ok(true) => {
            report.path_updated = true;
            report
                .path_files_cleaned
                .push(install_dir.to_string_lossy().to_string());
            report.steps.push(format!(
                "{} quitar del PATH de usuario: {}",
                if dry_run { "PLAN" } else { "OK  " },
                install_dir.display()
            ));
        }
        Ok(false) => {}
        Err(e) => report
            .warnings
            .push(format!("No se pudo actualizar el PATH de usuario: {e}")),
    }
    #[cfg(unix)]
    match unix_uninstall_path(manifest, dry_run) {
        Ok(files) => {
            if !files.is_empty() {
                report.path_updated = true;
                for f in &files {
                    report.steps.push(format!(
                        "{} limpiar PATH en {}",
                        if dry_run { "PLAN" } else { "OK  " },
                        f
                    ));
                }
                report.path_files_cleaned = files;
            }
        }
        Err(e) => report
            .warnings
            .push(format!("No se pudieron limpiar los archivos de perfil: {e}")),
    }

    // 5. Estado, manifiesto, datos y caché de Wrench.
    if state_file.is_file() {
        if dry_run {
            report.state_file_removed = true;
            report
                .steps
                .push(format!("PLAN eliminar estado {}", state_file.display()));
        } else {
            match fs::remove_file(&state_file) {
                Ok(_) => {
                    report.state_file_removed = true;
                    report
                        .steps
                        .push(format!("Eliminar estado {}", state_file.display()));
                }
                Err(e) => report
                    .warnings
                    .push(format!("No se pudo eliminar {}: {e}", state_file.display())),
            }
        }
    }

    let manifest_file = manifest_path();
    if manifest_file.is_file() && !dry_run {
        let _ = fs::remove_file(&manifest_file);
    }

    let (data_removed, data_warn) = remove_tree_root(&data_root, dry_run, "de datos");
    report.data_root_removed = data_removed;
    if let Some(w) = data_warn {
        report.warnings.push(w);
    } else if data_removed {
        report.steps.push(format!(
            "{} eliminar raíz de datos {}",
            if dry_run { "PLAN" } else { "OK  " },
            data_root.display()
        ));
    }

    let (cache_removed, cache_warn) = remove_tree_root(&cache_root, dry_run, "de caché");
    report.cache_root_removed = cache_removed;
    if let Some(w) = cache_warn {
        report.warnings.push(w);
    } else if cache_removed {
        report.steps.push(format!(
            "{} eliminar raíz de caché {}",
            if dry_run { "PLAN" } else { "OK  " },
            cache_root.display()
        ));
    }

    // 6. Ejecutable de Wrench y su directorio de instalación.
    let created_install_dir = manifest
        .map(|m| m.created_install_dir)
        .unwrap_or(false);
    let current_exe = std::env::current_exe().ok();
    let running_same = current_exe
        .as_ref()
        .map(|c| same_path(c, &binary_path))
        .unwrap_or(false);
    let running_from_target = running_same && !opts.from_installer;

    if binary_path.is_file() || running_from_target {
        if dry_run {
            report.binary_removed = true;
            report
                .steps
                .push(format!("PLAN eliminar binario {}", binary_path.display()));
            cleanup_install_dir(&install_dir, created_install_dir, &mut report, true);
        } else if running_from_target {
            #[cfg(windows)]
            {
                match schedule_windows_self_delete(&binary_path, &install_dir, created_install_dir) {
                    Ok(_) => {
                        report.binary_removed = false;
                        report.binary_note =
                            "El ejecutable en uso se eliminará automáticamente al cerrar Wrench."
                                .into();
                        report.steps.push(format!(
                            "Eliminación programada de {} al finalizar el proceso",
                            binary_path.display()
                        ));
                    }
                    Err(e) => report.warnings.push(e.to_string()),
                }
            }
            #[cfg(unix)]
            {
                match fs::remove_file(&binary_path) {
                    Ok(_) => {
                        report.binary_removed = true;
                        report
                            .steps
                            .push(format!("Eliminar binario {}", binary_path.display()));
                        cleanup_install_dir(&install_dir, created_install_dir, &mut report, false);
                    }
                    Err(e) => report.warnings.push(format!(
                        "No se pudo eliminar el binario {}: {e}",
                        binary_path.display()
                    )),
                }
            }
            #[cfg(not(any(windows, unix)))]
            {
                report.warnings.push(
                    "No se puede eliminar el ejecutable en uso en este sistema operativo.".into(),
                );
            }
        } else {
            match fs::remove_file(&binary_path) {
                Ok(_) => {
                    report.binary_removed = true;
                    report
                        .steps
                        .push(format!("Eliminar binario {}", binary_path.display()));
                    cleanup_install_dir(&install_dir, created_install_dir, &mut report, false);
                }
                Err(e) => report.warnings.push(format!(
                    "No se pudo eliminar el binario {}: {e}",
                    binary_path.display()
                )),
            }
        }
    } else {
        report.binary_note = "El binario ya no estaba en la ubicación de instalación.".into();
        cleanup_install_dir(&install_dir, created_install_dir, &mut report, false);
    }

    report
}

fn print_install_text(report: &InstallReport) {
    println!("=== Wrench instalado ===");
    println!("  Versión:   {}", report.version);
    println!("  Origen:    {}", report.source);
    println!("  Directorio: {}", report.install_dir);
    println!("  Binario:   {}", report.binary_path);
    if report.path_updated {
        println!("  PATH:      actualizado");
    } else {
        println!("  PATH:      sin cambios");
    }
    if report.verified {
        println!("  Verificación: OK ({})", report.version_output);
    }
    for note in &report.notes {
        println!("  [nota] {note}");
    }
}

fn print_uninstall_text(report: &UninstallReport) {
    println!(
        "=== Desinstalación completa de Wrench ({}) ===",
        if report.dry_run { "DRY-RUN" } else { "REAL" }
    );
    if !report.binary_removed && report.binary_note.is_empty() {
        println!("  Binario: no estaba instalado o no se modificó.");
    }
    if !report.binary_note.is_empty() {
        println!("  Binario: {}", report.binary_note);
    }
    if !report.packages_removed.is_empty() {
        println!(
            "  Paquetes desinstalados: {}",
            report.packages_removed.join(", ")
        );
    }
    if !report.environments_cleaned.is_empty() {
        println!(
            "  Entornos limpiados: {}",
            report.environments_cleaned.join(", ")
        );
    }
    if !report.recipe_dirs_removed.is_empty() {
        println!(
            "  Directorios de recetas eliminados: {}",
            report.recipe_dirs_removed.join(", ")
        );
    }
    if report.state_file_removed {
        println!("  Estado eliminado: {}", report.state_file);
    }
    if report.data_root_removed {
        println!("  Datos eliminados: {}", report.data_root);
    }
    if report.cache_root_removed {
        println!("  Caché eliminada: {}", report.cache_root);
    }
    for step in &report.steps {
        println!("  - {step}");
    }
    if !report.warnings.is_empty() {
        println!("Advertencias:");
        for w in &report.warnings {
            println!("  - {w}");
        }
    }
    if report.dry_run {
        println!("\nDRY-RUN: no se modificó el sistema.");
    } else {
        println!("\nWrench y sus datos fueron eliminados sin dejar rastro.");
        if report.binary_note.contains("cerrar Wrench") {
            println!("El ejecutable en uso se borrará automáticamente al cerrar este proceso.");
        }
    }
}

pub fn uninstall_cli(opts: UninstallOptions) -> Result<UninstallReport> {
    let manifest = load_manifest();
    let install_dir = if let Some(dir) = &opts.install_dir_override {
        dir.clone()
    } else if let Some(m) = &manifest {
        if !m.install_dir.trim().is_empty() {
            PathBuf::from(&m.install_dir)
        } else {
            resolve_install_dir(None)
        }
    } else {
        resolve_install_dir(None)
    };

    if !opts.yes && !opts.dry_run {
        let st = state::load_state().ok();
        let pkg_count = st.as_ref().map(|s| s.packages.len()).unwrap_or(0);
        let env_count = st.as_ref().map(|s| s.environments.len()).unwrap_or(0);
        let recipe_count = st.as_ref().map(|s| s.recipes.len()).unwrap_or(0);
        if opts.json_output {
            return Err(WrenchError::msg(
                "La desinstalación completa requiere confirmación; usa `--yes` junto con `--json`.",
            ));
        }
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        if !stdin.is_terminal() || !stdout.is_terminal() {
            return Err(WrenchError::msg(
                "La desinstalación completa requiere confirmación; ejecútala en una terminal interactiva o usa `--yes`.",
            ));
        }
        println!("Se eliminará Wrench por completo:");
        println!("  - Binario instalado: {}", install_dir.display());
        println!("  - {pkg_count} paquete(s), {env_count} entorno(s) y {recipe_count} receta(s) registrados");
        println!(
            "  - Estado, datos, caché y entradas del PATH creadas por Wrench ({} y {})",
            paths::data_root().display(),
            paths::cache_root().display()
        );
        print!("¿Desinstalar Wrench y todo lo que instaló? [s/N]: ");
        let _ = stdout.lock().flush();
        let mut line = String::new();
        if stdin.read_line(&mut line).is_err()
            || !matches!(
                line.trim().to_ascii_lowercase().as_str(),
                "s" | "si" | "sí" | "y" | "yes"
            )
        {
            return Err(WrenchError::msg(
                "Desinstalación cancelada. No se modificó el sistema.",
            ));
        }
    }

    let report = perform_uninstall(&opts, manifest.as_ref());
    if opts.json_output {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_uninstall_text(&report);
    }
    Ok(report)
}

pub fn print_install_report(report: &InstallReport, json_output: bool) -> Result<()> {
    if json_output {
        println!("{}", serde_json::to_string_pretty(report)?);
    } else {
        print_install_text(report);
    }
    Ok(())
}
