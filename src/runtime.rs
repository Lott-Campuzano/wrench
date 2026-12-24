use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::backend::{
    self, container_image, container_name, container_runtime, darling_bin, lsm_bin, proton_info,
    wsm_bin, wsm_cmd_template, wsml_bin, Backend, ProtonKind, ResolvedBackend,
};
use crate::error::{Result, WrenchError};
use crate::paths::{cache_subdir, downloads_dir};
use crate::sources::model::{
    BrewKind, PackageFormat, PackageInfo, SourceId,
};
use crate::sources::{self, brew, cask, choco};
use crate::state::{
    now_unix, packages_in_environment, EnvironmentRecord, HostDep, PackageRecord, State,
};
use crate::util::{self, quote_arg, CommandSpec, SourceCommand};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedStep {
    pub label: String,
    pub command: String,
    pub display: String,
    pub dry_run: bool,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub planned: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub environment: Option<EnvironmentRecord>,
    pub artifact: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveOutcome {
    pub planned: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupOutcome {
    pub planned: Vec<PlannedStep>,
    pub executed: Vec<String>,
    pub notes: Vec<String>,
    pub environment_removed: bool,
}

/// Información de instalación de una fuente (para no-recetas).
pub struct InstallRequest<'a> {
    pub info: &'a PackageInfo,
    pub version: Option<&'a str>,
    pub dry_run: bool,
    pub silent: bool,
    pub backend: Option<&'a str>,
}

// ---------------------------------------------------------------------------
// Helpers de comandos
// ---------------------------------------------------------------------------

/// Refresca metadatos de una fuente usando su backend (nativo, WSL o contenedor).
pub fn run_refresh(source: SourceId, backend: Option<&str>, dry_run: bool) -> Result<RemoveOutcome> {
    let format = if source == SourceId::Brew {
        PackageFormat::Formula
    } else {
        PackageFormat::System
    };
    let res = backend::resolve(source, format, backend)?;
    let mut out = RemoveOutcome::default();
    if res.backend == Backend::Container {
        ensure_container(
            &res,
            source,
            dry_run,
            &mut out.planned,
            &mut out.executed,
        )?;
    }
    let cmds = if source == SourceId::Brew {
        vec![brew::update_cmd()]
    } else {
        sources::refresh_commands(source)
    };
    if cmds.is_empty() {
        out.notes.push(match source {
            SourceId::Choco => {
                "Chocolatey consulta el feed OData en cada operación; no hay refresco local de metadatos que ejecutar.".to_string()
            }
            _ => "Esta fuente no tiene comandos de refresco de metadatos.".to_string(),
        });
        return Ok(out);
    }
    for cmd in cmds {
        let spec = wrap_for_backend(&res, &cmd)?;
        let label = format!("Actualizar metadatos de {}", source.as_str());
        run_step(
            &label,
            &spec,
            dry_run,
            &mut out.planned,
            &mut out.executed,
        )?;
    }
    Ok(out)
}

fn source_env_prefix(cmd: &SourceCommand) -> String {
    let mut out = String::new();
    for (k, v) in &cmd.env {
        out.push_str(&format!("{k}={} ", quote_arg(v)));
    }
    out.push_str(&quote_arg(&cmd.program));
    for a in &cmd.args {
        out.push(' ');
        out.push_str(&quote_arg(a));
    }
    out
}

fn spec_from_source(cmd: &SourceCommand) -> CommandSpec {
    CommandSpec {
        program: cmd.program.clone(),
        args: cmd.args.clone(),
        env: cmd.env.clone(),
        display: None,
    }
}

fn sudo_prefix() -> Result<Vec<String>> {
    if cfg!(windows) {
        return Ok(Vec::new());
    }
    if util::is_root() {
        return Ok(Vec::new());
    }
    if let Ok(s) = std::env::var("WRENCH_SUDO") {
        let s = s.trim();
        if !s.is_empty() {
            let parts: Vec<String> = s.split_whitespace().map(|x| x.to_string()).collect();
            if !parts.is_empty() {
                return Ok(parts);
            }
        }
    }
    if let Some(sudo) = util::which(&["sudo", "doas", "pkexec"]) {
        if sudo.to_ascii_lowercase().contains("pkexec") {
            return Ok(vec![sudo]);
        }
        return Ok(vec![sudo, "--".to_string()]);
    }
    Err(WrenchError::msg(
        "Se requieren privilegios de administrador y no se encontró sudo/doas/pkexec. Ejecuta como root o define WRENCH_SUDO.",
    ))
}

pub fn native_spec(cmd: &SourceCommand) -> Result<CommandSpec> {
    let mut spec = spec_from_source(cmd);
    if cmd.elevated && !cfg!(windows) && !util::is_root() {
        let prefix = sudo_prefix()?;
        let mut args = prefix.clone();
        args.push(spec.program.clone());
        args.extend(spec.args.clone());
        spec.program = args.remove(0);
        spec.args = args;
        spec.display = Some(format!("sudo -- {}", source_env_prefix(cmd)));
    }
    Ok(spec)
}

fn wrap_for_backend(res: &ResolvedBackend, cmd: &SourceCommand) -> Result<CommandSpec> {
    match res.backend {
        Backend::Native => native_spec(cmd),
        Backend::Wsl => {
            let distro = res
                .wsl_distro
                .clone()
                .ok_or_else(|| WrenchError::msg("Falta la distro WSL en el backend resuelto"))?;
            let exe = backend::wsl_exe();
            let mut args: Vec<String> = vec!["-d".into(), distro.clone()];
            if cmd.elevated {
                args.push("-u".into());
                args.push("root".into());
            }
            args.extend(["--exec", "bash", "-lc", "exec \"$@\"", "bash"].map(|s| s.to_string()));
            if !cmd.env.is_empty() {
                args.push("env".into());
                for (k, v) in &cmd.env {
                    args.push(format!("{k}={v}"));
                }
            }
            args.push(cmd.program.clone());
            args.extend(cmd.args.iter().cloned());
            let display = format!("wsl -d {distro} -- {}", source_env_prefix(cmd));
            Ok(CommandSpec {
                program: exe,
                args,
                env: Vec::new(),
                display: Some(display),
            })
        }
        Backend::Container => {
            let runtime = container_runtime()
                .ok_or_else(|| WrenchError::msg("No se encontró Docker ni Podman"))?;
            let name = res
                .container
                .clone()
                .ok_or_else(|| WrenchError::msg("Falta el nombre de contenedor en el backend"))?;
            let mut args: Vec<String> = vec!["exec".into()];
            for (k, v) in &cmd.env {
                args.push("-e".into());
                args.push(format!("{k}={v}"));
            }
            args.push(name.clone());
            args.push(cmd.program.clone());
            args.extend(cmd.args.iter().cloned());
            Ok(CommandSpec {
                program: runtime,
                args,
                env: Vec::new(),
                display: Some(format!("[container {name}] {}", source_env_prefix(cmd))),
            })
        }
        other => Err(WrenchError::unsupported(format!(
            "El backend '{}' no ejecuta comandos nativos de fuentes directamente",
            other.as_str()
        ))),
    }
}

/// Ejecuta un `SourceCommand` capturando su stdout dentro del backend resuelto
/// (nativo, WSL o contenedor). Útil para búsquedas/consultas de metadatos.
pub fn capture_in_backend(
    source: SourceId,
    format: PackageFormat,
    backend: Option<&str>,
    cmd: &SourceCommand,
) -> Result<String> {
    let res = backend::resolve(source, format, backend)?;
    match res.backend {
        Backend::Native => {
            let spec = native_spec(cmd)?;
            util::capture_command(&spec)
        }
        Backend::Wsl | Backend::Container => {
            if res.backend == Backend::Container {
                let mut planned = Vec::new();
                let mut executed = Vec::new();
                ensure_container(&res, source, false, &mut planned, &mut executed)?;
            }
            let spec = wrap_for_backend(&res, cmd)?;
            util::capture_command(&spec)
        }
        other => Err(WrenchError::unsupported(format!(
            "No se pueden consultar metadatos de {} mediante el backend '{}'",
            source.as_str(),
            other.as_str()
        ))),
    }
}

pub fn execute_spec(spec: &CommandSpec) -> Result<()> {
    util::run_streaming(spec)
}

fn record_planned(out: &mut Vec<PlannedStep>, label: &str, spec: &CommandSpec, dry_run: bool) {
    let display = spec.render();
    out.push(PlannedStep {
        label: label.to_string(),
        command: display.clone(),
        display,
        dry_run,
    });
}

/// Ejecuta (o solo planifica) un CommandSpec y lo deja en las listas de salida.
fn run_step(
    label: &str,
    spec: &CommandSpec,
    dry_run: bool,
    planned: &mut Vec<PlannedStep>,
    executed: &mut Vec<String>,
) -> Result<()> {
    record_planned(planned, label, spec, dry_run);
    if !dry_run {
        execute_spec(spec)?;
        executed.push(format!("{label}: {}", spec.render()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Contenedores
// ---------------------------------------------------------------------------

fn container_exists(runtime: &str, name: &str) -> bool {
    util::run_capture(runtime, &["inspect".to_string(), name.to_string()]).is_some()
}

fn ensure_container(
    res: &ResolvedBackend,
    source: SourceId,
    dry_run: bool,
    planned: &mut Vec<PlannedStep>,
    executed: &mut Vec<String>,
) -> Result<()> {
    let runtime = container_runtime()
        .ok_or_else(|| WrenchError::msg("No se encontró Docker ni Podman"))?;
    let name = res
        .container
        .clone()
        .unwrap_or_else(|| container_name(source));
    let exists = container_exists(&runtime, &name);
    let spec = if exists {
        CommandSpec::new(runtime, vec!["start".into(), name.clone()])
    } else {
        let image = container_image(source).to_string();
        CommandSpec::new(
            runtime,
            vec![
                "run".into(),
                "-d".into(),
                "--name".into(),
                name.clone(),
                image,
                "sleep".into(),
                "infinity".into(),
            ],
        )
    };
    let label = if exists {
        format!("Asegurar contenedor activo '{name}'")
    } else {
        format!("Crear contenedor estable '{name}'")
    };
    run_step(&label, &spec, dry_run, planned, executed)
}

// ---------------------------------------------------------------------------
// Instalación estándar (Native / WSL / Container)
// ---------------------------------------------------------------------------

fn install_standard(
    req: &InstallRequest,
    res: &ResolvedBackend,
    planned: &mut Vec<PlannedStep>,
    executed: &mut Vec<String>,
) -> Result<()> {
    if res.backend == Backend::Container {
        ensure_container(res, req.info.source, req.dry_run, planned, executed)?;
    }
    for cmd in sources::refresh_commands(req.info.source) {
        let spec = wrap_for_backend(res, &cmd)?;
        let label = format!("Actualizar metadatos de {}", req.info.source.as_str());
        run_step(&label, &spec, req.dry_run, planned, executed)?;
    }
    let install_cmds = sources::install_commands(req.info.source, req.info, req.version);
    for cmd in install_cmds {
        let spec = wrap_for_backend(res, &cmd)?;
        let label = format!("Instalar {}:{}", req.info.source.as_str(), req.info.name);
        run_step(&label, &spec, req.dry_run, planned, executed)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Wine / Proton
// ---------------------------------------------------------------------------

fn mac_wine_candidates() -> Option<String> {
    for p in [
        "/Applications/Wine Stable.app/Contents/Resources/wine/bin/wine64",
        "/Applications/Wine Stable.app/Contents/Resources/wine/bin/wine",
        "/Applications/Wine Stable.app/Contents/MacOS/wine",
    ] {
        if Path::new(p).is_file() {
            return Some(p.to_string());
        }
    }
    None
}

fn provision_wine_spec() -> Result<(String, CommandSpec, HostDep)> {
    let host = crate::platform::HostOs::current();
    match host {
        crate::platform::HostOs::Linux => {
            if sources::apt::available_native() {
                let cmd = SourceCommand::new("apt-get", vec!["install".into(), "-y".into(), "wine".into()])
                    .with_env("DEBIAN_FRONTEND", "noninteractive")
                    .elevated();
                let spec = native_spec(&cmd)?;
                Ok((
                    "Instalar runtime Wine (APT)".to_string(),
                    spec,
                    HostDep::runtime("wine", "apt"),
                ))
            } else if sources::pacman::available_native() {
                let cmd = SourceCommand::new(
                    "pacman",
                    vec![
                        "-S".into(),
                        "--noconfirm".into(),
                        "--needed".into(),
                        "wine".into(),
                    ],
                )
                .elevated();
                let spec = native_spec(&cmd)?;
                Ok((
                    "Instalar runtime Wine (pacman)".to_string(),
                    spec,
                    HostDep::runtime("wine", "pacman"),
                ))
            } else {
                Err(WrenchError::unsupported(
                    "Wine no está instalado y no hay APT/pacman para aprovisionarlo. Instala Wine manualmente o define WRENCH_PROTON_BIN.",
                ))
            }
        }
        crate::platform::HostOs::MacOs => {
            if brew::available_native() {
                let mut spec = spec_from_source(&brew::install_cmd(BrewKind::Cask, "wine-stable"));
                spec.args = vec!["install".into(), "--cask".into(), "wine-stable".into()];
                Ok((
                    "Instalar runtime Wine (Homebrew cask wine-stable)".to_string(),
                    spec,
                    HostDep::runtime("wine-stable", "brew-cask"),
                ))
            } else {
                Err(WrenchError::unsupported(
                    "Wine no está instalado y Homebrew no está disponible. Instala Wine manualmente o define WRENCH_WINE_BIN.",
                ))
            }
        }
        _ => Err(WrenchError::unsupported("Wine no está disponible en Windows")),
    }
}

fn ensure_wine(
    res: &ResolvedBackend,
    dry_run: bool,
    planned: &mut Vec<PlannedStep>,
    executed: &mut Vec<String>,
) -> Result<(String, Vec<HostDep>)> {
    if let Some(bin) = backend::wine_bin() {
        return Ok((bin, Vec::new()));
    }
    let (label, spec, dep) = provision_wine_spec()?;
    run_step(&label, &spec, dry_run, planned, executed)?;
    if dry_run {
        return Ok(("wine".to_string(), vec![dep]));
    }
    let bin = backend::wine_bin()
        .or_else(mac_wine_candidates)
        .ok_or_else(|| {
            WrenchError::msg(
                "Wine se instaló pero no se encontró el ejecutable `wine` en PATH. Define WRENCH_WINE_BIN con la ruta al binario.",
            )
        })?;
    // Conservar prefijo del entorno si aplica
    let _ = res;
    Ok((bin, vec![dep]))
}

fn wine_installer_spec(
    wine: &str,
    installer: &Path,
    prefix: &Path,
    silent: bool,
) -> CommandSpec {
    let mut args: Vec<String> = Vec::new();
    let display_installer = installer.to_string_lossy().to_string();
    let ext = installer
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "msi" {
        args.extend([
            "msiexec".to_string(),
            "/i".to_string(),
            display_installer.clone(),
            "/qn".to_string(),
        ]);
    } else {
        args.push(display_installer.clone());
        if silent {
            args.push("/S".to_string());
        }
    }
    let mut spec = CommandSpec::new(wine.to_string(), args);
    spec.env.push(("WINEPREFIX".into(), prefix.to_string_lossy().to_string()));
    spec.env.push(("WINEDEBUG".into(), "-all".into()));
    spec.display = Some(format!(
        "WINEPREFIX={} WINEDEBUG=-all {wine} {}",
        quote_arg(&prefix.to_string_lossy()),
        spec.args
            .iter()
            .map(|a| quote_arg(a))
            .collect::<Vec<_>>()
            .join(" ")
    ));
    spec
}

fn init_wine_prefix(
    res: &ResolvedBackend,
    wine: &str,
    dry_run: bool,
    planned: &mut Vec<PlannedStep>,
    executed: &mut Vec<String>,
) -> Result<()> {
    let Some(root) = &res.root else {
        return Ok(());
    };
    if root.is_dir() {
        return Ok(());
    }
    let (prog, args) = match backend::wineboot_bin(wine) {
        Some(wb) => (wb, vec!["--init".to_string()]),
        None => (wine.to_string(), vec!["wineboot".to_string(), "--init".to_string()]),
    };
    let mut spec = CommandSpec::new(prog, args);
    spec.env.push(("WINEPREFIX".into(), root.to_string_lossy().to_string()));
    spec.env.push(("WINEDEBUG".into(), "-all".into()));
    spec.display = Some(format!(
        "WINEPREFIX={} WINEDEBUG=-all wineboot --init",
        quote_arg(&root.to_string_lossy())
    ));
    if !dry_run {
        std::fs::create_dir_all(root)?;
    }
    run_step("Inicializar prefijo Wine", &spec, dry_run, planned, executed)
}

fn find_installer_in(dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 6 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out, depth + 1);
            } else {
                let ext = p
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "exe" || ext == "msi" {
                    out.push(p);
                }
            }
        }
    }
    walk(dir, &mut candidates, 0);
    candidates.retain(|p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        !(name.contains("unins") || name.contains("uninstall") || name.contains("setup-uninstall"))
    });
    candidates.sort_by(|a, b| {
        let score = |p: &Path| -> i32 {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let mut s = 0;
            if name.contains("setup") || name.contains("install") {
                s += 20;
            }
            if p.extension().map(|e| e == "msi").unwrap_or(false) {
                s += 10;
            }
            if p.to_string_lossy().to_ascii_lowercase().contains("tools") {
                s += 5;
            }
            s
        };
        score(b).cmp(&score(a)).then_with(|| a.cmp(b))
    });
    candidates.into_iter().next()
}

fn prepare_choco_installer(info: &PackageInfo, version: &str) -> Result<PathBuf> {
    let nupkg = sources::download_choco_nupkg(&info.name, version)?;
    let extract_dir = cache_subdir("choco")
        .join("extracted")
        .join(format!("{}.{}", info.name, version));
    if !extract_dir.is_dir() {
        std::fs::create_dir_all(&extract_dir)?;
        sources::extract_nupkg(&nupkg, &extract_dir)?;
    }
    find_installer_in(&extract_dir).ok_or_else(|| {
        WrenchError::msg(format!(
            "El paquete Chocolatey {} {} no contiene un instalador .exe/.msi en su interior (paquetes basados solo en scripts PowerShell no son ejecutables con Wine/Proton).",
            info.name, version
        ))
    })
}

fn install_choco(
    req: &InstallRequest,
    res: &ResolvedBackend,
    env: &mut EnvironmentRecord,
    outcome: &mut InstallOutcome,
) -> Result<()> {
    let version = req
        .version
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| req.info.version.clone());
    match res.backend {
        Backend::Wine => {
            let wine = {
                let (w, deps) = ensure_wine(
                    res,
                    req.dry_run,
                    &mut outcome.planned,
                    &mut outcome.executed,
                )?;
                for d in deps {
                    if !env
                        .host_deps
                        .iter()
                        .any(|x| x.name == d.name && x.manager == d.manager)
                    {
                        env.host_deps.push(d);
                    }
                }
                w
            };
            init_wine_prefix(
                res,
                &wine,
                req.dry_run,
                &mut outcome.planned,
                &mut outcome.executed,
            )?;
            let root = res
                .root
                .clone()
                .unwrap_or_else(crate::paths::default_wine_prefix);
            if req.dry_run {
                let url = choco::nupkg_url(&req.info.name, &version);
                outcome.planned.push(PlannedStep {
                    label: format!("Descargar y extraer {} {}", req.info.name, version),
                    command: format!("descargar {url} y extraer .exe/.msi"),
                    display: format!("descargar {url} y extraer .exe/.msi"),
                    dry_run: true,
                });
                let fake = root.join("installer.exe");
                let spec = wine_installer_spec(&wine, &fake, &root, req.silent);
                record_planned(&mut outcome.planned, "Instalar con Wine", &spec, true);
                return Ok(());
            }
            let installer = prepare_choco_installer(req.info, &version)?;
            outcome.artifact = Some(installer.to_string_lossy().to_string());
            let spec = wine_installer_spec(&wine, &installer, &root, req.silent);
            run_step(
                "Instalar con Wine",
                &spec,
                false,
                &mut outcome.planned,
                &mut outcome.executed,
            )?;
        }
        Backend::Proton => {
            let info = proton_info().ok_or_else(|| {
                WrenchError::unsupported("No se encontró Proton/umu-run para el backend Proton")
            })?;
            let root = res
                .root
                .clone()
                .unwrap_or_else(crate::paths::default_proton_prefix);
            if req.dry_run {
                let url = choco::nupkg_url(&req.info.name, &version);
                outcome.planned.push(PlannedStep {
                    label: format!("Descargar y extraer {} {}", req.info.name, version),
                    command: format!("descargar {url} y extraer .exe"),
                    display: format!("descargar {url} y extraer .exe"),
                    dry_run: true,
                });
                let fake = root.join("installer.exe");
                let mut spec = build_proton_spec(&info, &fake, &root, req.silent);
                spec.display = Some(format!("Proton: {}", spec.render()));
                record_planned(&mut outcome.planned, "Instalar con Proton", &spec, true);
                return Ok(());
            }
            let installer = prepare_choco_installer(req.info, &version)?;
            let ext = installer
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "msi" {
                return Err(WrenchError::unsupported(
                    "El paquete solo contiene un .msi y el backend Proton no invoca msiexec directamente; usa --backend wine.",
                ));
            }
            outcome.artifact = Some(installer.to_string_lossy().to_string());
            let spec = build_proton_spec(&info, &installer, &root, req.silent);
            run_step(
                "Instalar con Proton",
                &spec,
                false,
                &mut outcome.planned,
                &mut outcome.executed,
            )?;
        }
        _ => {
            return Err(WrenchError::msg(
                "install_choco llamado con un backend que no es Wine/Proton",
            ))
        }
    }
    Ok(())
}

fn build_proton_spec(
    info: &backend::ProtonInfo,
    installer: &Path,
    root: &Path,
    silent: bool,
) -> CommandSpec {
    let mut args: Vec<String> = Vec::new();
    let mut spec = match info.kind {
        ProtonKind::Umu => {
            args.push(installer.to_string_lossy().to_string());
            if silent {
                args.push("/S".into());
            }
            let mut s = CommandSpec::new(info.bin.clone(), args);
            s.env
                .push(("WINEPREFIX".into(), root.to_string_lossy().to_string()));
            s.env.push(("WINEDEBUG".into(), "-all".into()));
            s
        }
        ProtonKind::Proton => {
            args.push("run".into());
            args.push(installer.to_string_lossy().to_string());
            if silent {
                args.push("/S".into());
            }
            let mut s = CommandSpec::new(info.bin.clone(), args);
            s.env
                .push(("STEAM_COMPAT_DATA_PATH".into(), root.to_string_lossy().to_string()));
            let steam = std::env::var("STEAM_COMPAT_CLIENT_INSTALL_PATH")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    let p = crate::paths::home_dir().join(".steam").join("steam");
                    if p.is_dir() {
                        Some(p.to_string_lossy().to_string())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| crate::paths::home_dir().to_string_lossy().to_string());
            s.env.push(("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), steam));
            s
        }
    };
    spec.display = Some(format!("[proton] {}", spec.render()));
    spec
}

// ---------------------------------------------------------------------------
// Casks (WSM / WSML / LSM / Darling)
// ---------------------------------------------------------------------------

pub fn artifact_extension(url: &str) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let last = no_query.rsplit('/').next().unwrap_or("");
    let lower = last.to_ascii_lowercase();
    for ext in [".dmg", ".pkg", ".mpkg", ".zip", ".app"] {
        if lower.ends_with(ext) {
            return ext.trim_start_matches('.').to_string();
        }
    }
    "dmg".to_string()
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn sanitize_version(v: &str) -> String {
    v.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn cask_artifact_path(token: &str, version: &str, url: &str) -> PathBuf {
    let ext = artifact_extension(url);
    downloads_dir()
        .join("casks")
        .join(format!("{token}-{}.{}", sanitize_version(version), ext))
}

fn cask_invocation(
    res: &ResolvedBackend,
    dest: &Path,
    detail: &cask::CaskDetail,
) -> Result<CommandSpec> {
    let dest_str = dest.to_string_lossy().to_string();
    match res.backend {
        Backend::Wsm => {
            if let Some(template) = wsm_cmd_template() {
                let quoted_dest = format!("\"{}\"", dest_str.replace('"', "\\\""));
                let cmdline = format!("{} {}", template, quoted_dest);
                return Ok(CommandSpec::new(
                    "cmd.exe",
                    vec!["/C".into(), cmdline.clone()],
                )
                .with_display(format!("WSM: {cmdline}")));
            }
            let wsm = wsm_bin().ok_or_else(|| {
                WrenchError::unsupported("WSM no está instalado o no se encontró WRENCH_WSM_BIN")
            })?;
            Ok(CommandSpec::new(wsm, vec![dest_str.clone()])
                .with_display(format!("wsm {dest_str}")))
        }
        Backend::WsmLinux => {
            let wsml = wsml_bin().ok_or_else(|| WrenchError::unsupported("WSML no está instalado"))?;
            Ok(CommandSpec::new(wsml, vec!["open".into(), dest_str.clone()])
                .with_display(format!("wsml open {dest_str}")))
        }
        Backend::Lsm => {
            let lsm = lsm_bin().ok_or_else(|| WrenchError::unsupported("LSM no está instalado"))?;
            Ok(CommandSpec::new(lsm, vec!["install".into(), dest_str.clone()])
                .with_display(format!("lsm install {dest_str}")))
        }
        Backend::Darling => {
            let darling =
                darling_bin().ok_or_else(|| WrenchError::unsupported("Darling no está instalado"))?;
            let ext = dest
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let mut args = if ext == "pkg" || ext == "mpkg" {
                vec![
                    "shell".to_string(),
                    "installer".to_string(),
                    "-pkg".to_string(),
                    dest_str.clone(),
                    "-target".to_string(),
                    "/".to_string(),
                ]
            } else {
                vec!["open".to_string(), dest_str.clone()]
            };
            let _ = &detail;
            let mut spec = CommandSpec::new(darling.clone(), std::mem::take(&mut args));
            spec.display = Some(format!("darling {}", spec.args.join(" ")));
            Ok(spec)
        }
        other => Err(WrenchError::unsupported(format!(
            "El backend '{}' no instala casks directamente",
            other.as_str()
        ))),
    }
}

fn install_cask_artifact(
    req: &InstallRequest,
    res: &ResolvedBackend,
    outcome: &mut InstallOutcome,
) -> Result<()> {
    let detail = match cask::fetch_detail(&req.info.name) {
        Ok(d) => d,
        Err(err) => {
            if req.dry_run {
                outcome.notes.push(format!(
                    "No se pudo consultar el detalle del cask para el plan: {err}"
                ));
                let fake = downloads_dir()
                    .join("casks")
                    .join(format!("{}-{}.dmg", req.info.name, req.info.version));
                let placeholder = cask::CaskDetail {
                    token: req.info.name.clone(),
                    name: req.info.name.clone(),
                    version: req.info.version.clone(),
                    desc: req.info.description.clone(),
                    homepage: req.info.homepage.clone(),
                    url: String::new(),
                    sha256: None,
                    apps: Vec::new(),
                };
                let spec = cask_invocation(res, &fake, &placeholder)?;
                record_planned(&mut outcome.planned, "Instalar artefacto macOS", &spec, true);
                return Ok(());
            }
            return Err(err);
        }
    };
    if crate::sources::model::version_looks_prerelease(&detail.version) {
        return Err(WrenchError::unstable(format!(
            "brew cask {} {}",
            detail.token, detail.version
        )));
    }
    let dest = cask_artifact_path(&detail.token, &detail.version, &detail.url);
    let dl_cmd = CommandSpec::new(
        "descargar",
        vec![
            detail.url.clone(),
            "->".into(),
            dest.to_string_lossy().to_string(),
        ],
    );
    let dl_label = format!("Descargar artefacto del cask '{}'", detail.token);
    if req.dry_run {
        record_planned(&mut outcome.planned, &dl_label, &dl_cmd, true);
        if let Some(sha) = &detail.sha256 {
            outcome.notes.push(format!("SHA-256 esperado: {sha}"));
        }
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !dest.is_file() {
            crate::http::download_to(&detail.url, &dest)?;
        }
        if let Some(expected) = &detail.sha256 {
            let actual = sha256_file(&dest)?;
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                let _ = std::fs::remove_file(&dest);
                return Err(WrenchError::msg(format!(
                    "SHA-256 no coincide para {}: esperado {expected}, obtenido {actual}. Descarga abortada.",
                    detail.token
                )));
            }
        }
        outcome.executed.push(format!(
            "{dl_label}: {} -> {}",
            detail.url,
            dest.display()
        ));
        outcome.artifact = Some(dest.to_string_lossy().to_string());
    }
    let spec = cask_invocation(res, &dest, &detail)?;
    run_step(
        "Instalar artefacto macOS",
        &spec,
        req.dry_run,
        &mut outcome.planned,
        &mut outcome.executed,
    )
}

// ---------------------------------------------------------------------------
// Punto de entrada: instalar
// ---------------------------------------------------------------------------

pub fn install(req: &InstallRequest) -> Result<InstallOutcome> {
    let res = backend::resolve(req.info.source, req.info.format, req.backend)?;
    let mut outcome = InstallOutcome::default();
    let mut env = EnvironmentRecord {
        id: res.env_id.clone(),
        label: res.env_label.clone(),
        backend: res.backend,
        root: res.root.as_ref().map(|p| p.to_string_lossy().to_string()),
        container: res.container.clone(),
        wsl_distro: res.wsl_distro.clone(),
        owned: res.owned,
        host_deps: Vec::new(),
        created_at: now_unix(),
    };

    match res.backend {
        Backend::Native | Backend::Wsl | Backend::Container => {
            install_standard(req, &res, &mut outcome.planned, &mut outcome.executed)?;
        }
        Backend::Wine | Backend::Proton => {
            install_choco(req, &res, &mut env, &mut outcome)?;
        }
        Backend::Wsm | Backend::WsmLinux | Backend::Lsm | Backend::Darling => {
            install_cask_artifact(req, &res, &mut outcome)?;
        }
    }
    outcome.environment = Some(env);
    outcome.notes.push(format!(
        "Backend: {} — {}",
        res.backend.as_str(),
        res.detail
    ));
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// Exec en backend
// ---------------------------------------------------------------------------

pub fn exec_in_backend(source: SourceId, backend: Option<&str>, args: &[String]) -> Result<()> {
    if args.is_empty() {
        return Err(WrenchError::msg("Debes indicar un comando tras `--`"));
    }
    let format = if source == SourceId::Brew {
        PackageFormat::Formula
    } else {
        PackageFormat::System
    };
    let res = backend::resolve(source, format, backend)?;
    match res.backend {
        Backend::Native => {
            let spec = CommandSpec::new(args[0].clone(), args[1..].to_vec());
            execute_spec(&spec)
        }
        Backend::Wsl => {
            let src = SourceCommand::new(args[0].clone(), args[1..].to_vec());
            let spec = wrap_for_backend(&res, &src)?;
            execute_spec(&spec)
        }
        Backend::Container => {
            let mut planned = Vec::new();
            let mut executed = Vec::new();
            ensure_container(&res, source, false, &mut planned, &mut executed)?;
            let src = SourceCommand::new(args[0].clone(), args[1..].to_vec());
            let spec = wrap_for_backend(&res, &src)?;
            execute_spec(&spec)
        }
        Backend::Wine => {
            let mut planned = Vec::new();
            let mut executed = Vec::new();
            let (wine, _) = ensure_wine(&res, false, &mut planned, &mut executed)?;
            init_wine_prefix(&res, &wine, false, &mut planned, &mut executed)?;
            let mut spec = CommandSpec::new(wine, args.to_vec());
            let prefix = res
                .root
                .clone()
                .unwrap_or_else(crate::paths::default_wine_prefix);
            spec.env.push(("WINEPREFIX".into(), prefix.to_string_lossy().to_string()));
            spec.env.push(("WINEDEBUG".into(), "-all".into()));
            execute_spec(&spec)
        }
        Backend::Proton => {
            let info = proton_info().ok_or_else(|| {
                WrenchError::unsupported("No se encontró Proton/umu-run para ejecutar el comando")
            })?;
            let root = res
                .root
                .clone()
                .unwrap_or_else(crate::paths::default_proton_prefix);
            let spec = build_proton_spec(&info, Path::new(&args[0]), &root, false);
            let mut spec = spec;
            if info.kind == ProtonKind::Proton && args.len() > 1 {
                spec.args.extend(args[1..].iter().cloned());
            } else if info.kind == ProtonKind::Umu {
                spec.args.extend(args[1..].iter().cloned());
            }
            execute_spec(&spec)
        }
        other => Err(WrenchError::unsupported(format!(
            "`pkg exec` no puede ejecutar comandos directamente en el backend '{}'",
            other.as_str()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Desinstalación
// ---------------------------------------------------------------------------

fn resolved_from_env(record: &PackageRecord, env: Option<&EnvironmentRecord>) -> ResolvedBackend {
    let (label, root, container, wsl, owned) = match env {
        Some(e) => (
            e.label.clone(),
            e.root.clone().map(PathBuf::from),
            e.container.clone(),
            e.wsl_distro.clone(),
            e.owned,
        ),
        None => (record.backend.label().to_string(), None, None, None, false),
    };
    ResolvedBackend {
        backend: record.backend,
        env_id: record.env_id.clone(),
        env_label: label,
        detail: String::new(),
        root,
        container,
        wsl_distro: wsl,
        owned,
    }
}

fn package_info_from_record(record: &PackageRecord) -> PackageInfo {
    PackageInfo {
        source: record.source,
        name: record.name.clone(),
        version: record.version.clone(),
        description: String::new(),
        channel: "stable".to_string(),
        origin: record.source.origin_os(),
        format: record.format,
        homepage: None,
    }
}

/// Genera y ejecuta (o planifica) la desinstalación de un paquete registrado.
/// No elimina el entorno ni dependencias del host; eso lo hace `cleanup_environment`.
pub fn remove_package(
    record: &PackageRecord,
    env: Option<&EnvironmentRecord>,
    dry_run: bool,
) -> Result<RemoveOutcome> {
    let mut out = RemoveOutcome::default();
    let res = resolved_from_env(record, env);
    match record.backend {
        Backend::Native | Backend::Wsl | Backend::Container => {
            if record.backend == Backend::Container {
                let runtime = container_runtime();
                let name = res
                    .container
                    .clone()
                    .unwrap_or_else(|| container_name(record.source));
                if runtime.is_none() || !container_exists(runtime.as_deref().unwrap_or(""), &name) {
                    out.notes.push(format!(
                        "El contenedor '{name}' ya no existe; solo se limpiará el registro de estado."
                    ));
                    return Ok(out);
                }
            }
            let info = package_info_from_record(record);
            for cmd in sources::remove_commands(record.source, &info) {
                let spec = wrap_for_backend(&res, &cmd)?;
                let label = format!("Desinstalar {}:{}", record.source.as_str(), record.name);
                run_step(
                    &label,
                    &spec,
                    dry_run,
                    &mut out.planned,
                    &mut out.executed,
                )?;
            }
        }
        Backend::Wine => {
            let artifact = record.artifact.as_ref().map(PathBuf::from);
            if let Some(path) = artifact {
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if ext == "msi" && path.is_file() {
                    if let Some(wine) = backend::wine_bin() {
                        let prefix = res
                            .root
                            .clone()
                            .unwrap_or_else(crate::paths::default_wine_prefix);
                        let mut spec = CommandSpec::new(
                            wine.clone(),
                            vec![
                                "msiexec".into(),
                                "/x".into(),
                                path.to_string_lossy().to_string(),
                                "/qn".into(),
                            ],
                        );
                        spec.env.push(("WINEPREFIX".into(), prefix.to_string_lossy().to_string()));
                        spec.env.push(("WINEDEBUG".into(), "-all".into()));
                        run_step(
                            "Desinstalar MSI con Wine",
                            &spec,
                            dry_run,
                            &mut out.planned,
                            &mut out.executed,
                        )?;
                        return Ok(out);
                    }
                }
            }
            out.notes.push(
                "Wine no ofrece desinstalación silenciosa fiable para instaladores .exe: se elimina el registro de Wrench. Si eliges desinstalar todo el entorno, se borrará el prefijo Wine completo.".into(),
            );
        }
        Backend::Proton => {
            out.notes.push(
                "Proton no expone desinstalador por paquete: se elimina el registro de Wrench. Desinstalar todo el entorno borra el prefijo Proton completo.".into(),
            );
        }
        Backend::Wsm => {
            out.notes.push(
                "WSM gestiona las apps macOS desde su biblioteca: quita la app desde WSM si deseas borrar sus datos. Wrench elimina el registro del paquete.".into(),
            );
        }
        Backend::WsmLinux => {
            out.notes.push(
                "WSML no documenta desinstalación por app: se elimina el registro de Wrench. Puedes gestionar las apps desde WSML.".into(),
            );
        }
        Backend::Lsm => {
            out.notes.push(
                "LSM no documenta desinstalación por app: se elimina el registro de Wrench. Puedes gestionar las apps desde la app LSM.".into(),
            );
        }
        Backend::Darling => {
            out.notes.push(
                "Darling no expone desinstalación por paquete: se elimina el registro de Wrench.".into(),
            );
        }
    }
    Ok(out)
}

fn host_dep_remove_commands(dep: &HostDep) -> Result<Vec<CommandSpec>> {
    match dep.manager.as_str() {
        "apt" => {
            let mut cmds = Vec::new();
            for cmd in sources::apt::remove_cmds(&dep.name) {
                cmds.push(native_spec(&cmd)?);
            }
            Ok(cmds)
        }
        "pacman" => Ok(vec![native_spec(&sources::pacman::remove_cmd(&dep.name))?]),
        "brew-cask" => {
            let cmds = brew::remove_cmds(BrewKind::Cask, &dep.name);
            Ok(cmds.iter().map(spec_from_source).collect())
        }
        "brew" => {
            let cmds = brew::remove_cmds(BrewKind::Formula, &dep.name);
            Ok(cmds.iter().map(spec_from_source).collect())
        }
        "choco" => Ok(vec![spec_from_source(&choco::remove_cmd(&dep.name))]),
        other => Err(WrenchError::msg(format!(
            "Gestor desconocido '{}' para dependencia '{}'",
            other, dep.name
        ))),
    }
}

/// Limpia el entorno de un paquete cuando el usuario elige desinstalar todo el
/// entorno: contenedor/prefijo, artefactos propios y dependencias del host que
/// Wrench instaló (si ningún otro entorno las usa).
pub fn cleanup_environment(
    env: &EnvironmentRecord,
    state: &State,
    dry_run: bool,
) -> Result<CleanupOutcome> {
    let mut out = CleanupOutcome::default();
    match env.backend {
        Backend::Container => {
            if let Some(name) = &env.container {
                if let Some(runtime) = container_runtime() {
                    if container_exists(&runtime, name) {
                        let spec = CommandSpec::new(
                            runtime,
                            vec!["rm".into(), "-f".into(), name.clone()],
                        );
                        run_step(
                            &format!("Eliminar contenedor '{name}'"),
                            &spec,
                            dry_run,
                            &mut out.planned,
                            &mut out.executed,
                        )?;
                        out.environment_removed = true;
                    } else {
                        out.notes
                            .push(format!("El contenedor '{name}' ya no existía."));
                        out.environment_removed = true;
                    }
                } else {
                    out.notes.push(
                        "No se encontró Docker/Podman; el contenedor no se pudo eliminar.".into(),
                    );
                }
            }
        }
        Backend::Wine | Backend::Proton => {
            if let Some(root) = &env.root {
                let path = PathBuf::from(root);
                if env.owned {
                    if path.exists() {
                        out.planned.push(PlannedStep {
                            label: format!("Eliminar prefijo {}", path.display()),
                            command: format!("rm -rf {}", quote_arg(&path.to_string_lossy())),
                            display: format!("rm -rf {}", quote_arg(&path.to_string_lossy())),
                            dry_run,
                        });
                        if !dry_run {
                            std::fs::remove_dir_all(&path)?;
                            out.executed
                                .push(format!("Eliminar prefijo {}", path.display()));
                        }
                    }
                    out.environment_removed = true;
                } else {
                    out.notes.push(format!(
                        "El prefijo {} lo configuró el usuario (variable de entorno); se conserva.",
                        path.display()
                    ));
                    out.environment_removed = false;
                }
            }
        }
        Backend::Wsl => {
            out.notes.push(format!(
                "La distro WSL '{}' no la creó Wrench; se conserva intacta.",
                env.wsl_distro.as_deref().unwrap_or("?")
            ));
            out.environment_removed = true;
        }
        Backend::Native => {
            out.environment_removed = true;
        }
        Backend::Wsm | Backend::WsmLinux | Backend::Lsm | Backend::Darling => {
            out.notes.push(format!(
                "El runtime '{}' no lo instala Wrench; se conserva. Solo se eliminan los registros de paquetes.",
                env.label
            ));
            out.environment_removed = true;
        }
    }

    // Dependencias del host instaladas por Wrench para este entorno.
    for dep in &env.host_deps {
        if crate::state::host_dep_used_by_other_env(state, dep, &env.id) {
            out.notes.push(format!(
                "La dependencia '{}' ({}) sigue siendo usada por otro entorno; no se desinstala.",
                dep.name, dep.manager
            ));
            continue;
        }
        match host_dep_remove_commands(dep) {
            Ok(cmds) => {
                for cmd in cmds {
                    let label = format!(
                        "Desinstalar dependencia del entorno '{}' ({})",
                        dep.name, dep.manager
                    );
                    run_step(&label, &cmd, dry_run, &mut out.planned, &mut out.executed)?;
                }
            }
            Err(err) => out.notes.push(format!(
                "No se pudo preparar la desinstalación de '{}': {err}",
                dep.name
            )),
        }
    }
    Ok(out)
}

/// ¿Quedan paquetes registrados en este entorno (excluyendo los indicados)?
pub fn environment_has_remaining_packages(
    state: &State,
    env_id: &str,
    removed_keys: &[String],
) -> bool {
    state
        .packages
        .values()
        .any(|p| p.env_id == env_id && !removed_keys.iter().any(|k| k.eq_ignore_ascii_case(&p.key)))
}

/// Lista paquetes que comparten entorno con `record` (posibles dependientes).
pub fn env_dependents(state: &State, record: &PackageRecord) -> Vec<PackageRecord> {
    packages_in_environment(state, &record.env_id, Some(&record.key))
        .into_iter()
        .cloned()
        .collect()
}
