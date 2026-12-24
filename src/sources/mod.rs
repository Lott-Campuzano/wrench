pub mod apt;
pub mod brew;
pub mod brew_api;
pub mod cask;
pub mod choco;
pub mod model;
pub mod pacman;

pub use crate::util::{CommandSpec, SourceCommand};
pub use model::{
    BrewKind, OriginOs, PackageFormat, PackageInfo, SourceId,
};

use crate::error::{Result, WrenchError};
use crate::util;

/// Busca un paquete usando el gestor nativo de la fuente (debe estar disponible).
pub fn search_native(source: SourceId, query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    match source {
        SourceId::Apt => search_apt(query, limit),
        SourceId::Pacman => search_pacman(query, limit),
        SourceId::Brew => search_brew(query, limit),
        SourceId::Choco => search_choco(query, limit),
    }
}

/// Busca usando APIs remotas (Chocolatey OData y Homebrew JSON) para fuentes
/// que no tienen gestor nativo en el host.
pub fn search_remote(source: SourceId, query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    match source {
        SourceId::Choco => choco::remote_search(query, limit),
        SourceId::Brew => search_brew_remote(query, limit),
        SourceId::Apt => Err(WrenchError::unsupported(
            "APT no tiene API remota; requiere backend WSL/Contenedor o host Debian/Ubuntu",
        )),
        SourceId::Pacman => Err(WrenchError::unsupported(
            "pacman no tiene API remota; requiere backend WSL/Contenedor o host Arch",
        )),
    }
}

fn brew_cask_to_package(info: &brew::BrewPkgInfo) -> PackageInfo {
    PackageInfo {
        source: SourceId::Brew,
        name: info.name.clone(),
        version: info.version.clone(),
        description: info.description.clone(),
        channel: "stable".to_string(),
        origin: OriginOs::MacOs,
        format: PackageFormat::Cask,
        homepage: info.homepage.clone(),
    }
}

fn search_apt(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    let out = util::capture_command(&apt::search_cmd(query))?;
    let names: Vec<String> = apt::parse_search(&out, limit.max(1) * 2)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let policy_out = util::capture_command(&apt::policy_cmd(&names)).unwrap_or_default();
    let policies = apt::parse_policy(&policy_out);
    let mut out = Vec::new();
    for name in names {
        if out.len() >= limit {
            break;
        }
        let Some(candidate) = policies.get(&name) else {
            continue;
        };
        if !candidate.stable || candidate.candidate.is_none() {
            continue;
        }
        let show = util::capture_command(&apt::show_cmd(&name)).unwrap_or_default();
        let (desc, homepage) = apt::parse_show(&show).unwrap_or_default();
        if let Some(info) = apt::candidate_to_info(&name, &desc, homepage, candidate) {
            if apt::is_stable(&info) {
                out.push(info);
            }
        }
    }
    Ok(out)
}

fn search_pacman(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    let out = util::capture_command(&pacman::search_cmd(query))?;
    let packages = pacman::parse_search(&out, limit.max(1));
    Ok(packages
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

fn search_brew(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    if !brew::available_native() {
        return search_brew_remote(query, limit);
    }
    let mut out = Vec::new();
    // Fórmulas
    if let Ok(raw) = util::capture_command(&brew::search_cmd(BrewKind::Formula, query)) {
        let names = brew::parse_search_names(&raw);
        if !names.is_empty() {
            let take = names.into_iter().take(limit.max(1)).collect::<Vec<_>>();
            if let Ok(json) = util::capture_command(&brew::info_cmd(BrewKind::Formula, &take)) {
                for info in brew::parse_info(&json, BrewKind::Formula) {
                    if out.len() >= limit {
                        break;
                    }
                    out.push(brew::to_package(&info));
                }
            }
        }
    }
    // Casks
    let remaining = limit.saturating_sub(out.len());
    if remaining > 0 {
        if let Ok(raw) = util::capture_command(&brew::search_cmd(BrewKind::Cask, query)) {
            let names = brew::parse_search_names(&raw);
            if !names.is_empty() {
                let take = names
                    .into_iter()
                    .take(remaining.max(1))
                    .collect::<Vec<_>>();
                if let Ok(json) = util::capture_command(&brew::info_cmd(BrewKind::Cask, &take)) {
                    for info in brew::parse_info(&json, BrewKind::Cask) {
                        if out.len() >= limit {
                            break;
                        }
                        out.push(brew::to_package(&info));
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn search_brew_remote(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    let mut out = Vec::new();
    // Casks primero (más habituales para apps de macOS)
    if let Ok(index) = cask::fetch_index() {
        for p in cask::search_index(&index, query, limit) {
            out.push(p);
        }
    }
    if out.len() < limit {
        if let Ok(formula_index) = brew_api::fetch_formula_index() {
            let remaining = limit - out.len();
            for p in brew_api::search_formula_index(&formula_index, query, remaining) {
                out.push(p);
            }
        }
    }
    if out.is_empty() {
        // Propaga un error útil si no había red/caché
        let _ = cask::fetch_index()?;
    }
    Ok(out)
}

fn search_choco(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    if choco::available_native() {
        match util::capture_command(&choco::search_cmd(query)) {
            Ok(out) => {
                let pairs = choco::parse_native_search(&out, limit.max(1));
                if !pairs.is_empty() {
                    let mut result: Vec<PackageInfo> = pairs
                        .into_iter()
                        .map(|(name, version)| PackageInfo {
                            source: SourceId::Choco,
                            name,
                            version,
                            description: String::new(),
                            channel: "stable".to_string(),
                            origin: OriginOs::Windows,
                            format: PackageFormat::System,
                            homepage: None,
                        })
                        .collect();
                    // Enriquece descripciones con el feed comunitario (mejor esfuerzo)
                    if let Ok(remote) = choco::remote_search(query, limit.max(1)) {
                        for item in remote {
                            if let Some(existing) =
                                result.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&item.name))
                            {
                                if existing.description.is_empty() {
                                    existing.description = item.description;
                                    existing.homepage = item.homepage;
                                }
                            }
                        }
                    }
                    result.truncate(limit);
                    return Ok(result);
                }
            }
            Err(_) => {}
        }
    }
    choco::remote_search(query, limit)
}

/// Obtiene información detallada de un paquete en una fuente.
pub fn info_native(source: SourceId, name: &str) -> Result<PackageInfo> {
    match source {
        SourceId::Apt => info_apt(name),
        SourceId::Pacman => info_pacman(name),
        SourceId::Brew => info_brew(name),
        SourceId::Choco => info_choco(name),
    }
}

fn info_apt(name: &str) -> Result<PackageInfo> {
    let policy_out = util::capture_command(&apt::policy_cmd(&[name.to_string()]))?;
    let policies = apt::parse_policy(&policy_out);
    let candidate = policies
        .get(name)
        .cloned()
        .unwrap_or_default();
    if candidate.candidate.is_none() {
        // Distingue versión inestable de inexistente
        if candidate.installed.is_none() {
            return Err(WrenchError::not_found(format!("apt:{name}")));
        }
    }
    if !candidate.stable {
        return Err(WrenchError::unstable(format!(
            "apt:{name} (fuentes: {})",
            candidate.unstable_sources.join(", ")
        )));
    }
    let candidate = policies
        .get(name)
        .cloned()
        .ok_or_else(|| WrenchError::not_found(format!("apt:{name}")))?;
    let show = util::capture_command(&apt::show_cmd(name)).unwrap_or_default();
    let (desc, homepage) = apt::parse_show(&show).unwrap_or_default();
    let info = apt::candidate_to_info(name, &desc, homepage, &candidate)
        .ok_or_else(|| WrenchError::not_found(format!("apt:{name}")))?;
    if !apt::is_stable(&info) {
        return Err(WrenchError::unstable(format!("apt:{name} {}", info.version)));
    }
    Ok(info)
}

pub fn info_pacman(name: &str) -> Result<PackageInfo> {
    let out = util::capture_command(&pacman::info_cmd(name))?;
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

pub fn info_brew(name: &str) -> Result<PackageInfo> {
    if brew::available_native() {
        if let Ok(info) = brew::info_single(BrewKind::Formula, name) {
            return Ok(brew::to_package(&info));
        }
        if let Ok(info) = brew::info_single(BrewKind::Cask, name) {
            return Ok(brew_cask_to_package(&info));
        }
    }
    // API remota: cask primero si parece app/cask, luego fórmula
    if let Ok(detail) = cask::fetch_detail(name) {
        if model::version_looks_prerelease(&detail.version) {
            return Err(WrenchError::unstable(format!(
                "brew cask {name} {}",
                detail.version
            )));
        }
        return Ok(cask::detail_to_info(&detail));
    }
    if let Ok(formula) = brew_api::fetch_formula(name) {
        if model::version_looks_prerelease(&formula.version) {
            return Err(WrenchError::unstable(format!(
                "brew formula {name} {}",
                formula.version
            )));
        }
        return Ok(brew_api::formula_to_package(&formula));
    }
    Err(WrenchError::not_found(format!(
        "brew:{name} (no encontrado como cask ni fórmula estable)"
    )))
}

pub fn info_choco(name: &str) -> Result<PackageInfo> {
    if let Some(entry) = choco::remote_info(name)? {
        return Ok(entry.to_package());
    }
    Err(WrenchError::not_found(format!(
        "choco:{name} (sin versión estable en el feed comunitario)"
    )))
}

/// Comandos de instalación nativos de una fuente.
pub fn install_commands(source: SourceId, info: &PackageInfo, version: Option<&str>) -> Vec<SourceCommand> {
    match source {
        SourceId::Apt => apt::install_cmds(&info.name, version),
        SourceId::Pacman => vec![pacman::install_cmd(&info.name)],
        SourceId::Brew => {
            let kind = info.format.brew_kind().unwrap_or(BrewKind::Formula);
            vec![brew::install_cmd(kind, &info.name)]
        }
        SourceId::Choco => vec![choco::install_cmd(&info.name, version)],
    }
}

/// Comandos de actualización/refresco de metadatos para una fuente.
pub fn refresh_commands(source: SourceId) -> Vec<SourceCommand> {
    match source {
        SourceId::Apt => vec![
            apt::base_env_public(SourceCommand::new("apt-get", vec!["update".into()])),
        ],
        SourceId::Pacman => vec![pacman::base_env_public(SourceCommand::new(
            "pacman",
            vec!["-Sy".into(), "--noconfirm".into()],
        ))],
        SourceId::Brew => Vec::new(),
        SourceId::Choco => Vec::new(),
    }
}

/// Comandos de desinstalación nativos de una fuente.
pub fn remove_commands(source: SourceId, info: &PackageInfo) -> Vec<SourceCommand> {
    match source {
        SourceId::Apt => apt::remove_cmds(&info.name),
        SourceId::Pacman => vec![pacman::remove_cmd(&info.name)],
        SourceId::Brew => {
            let kind = info.format.brew_kind().unwrap_or(BrewKind::Formula);
            brew::remove_cmds(kind, &info.name)
        }
        SourceId::Choco => vec![choco::remove_cmd(&info.name)],
    }
}

/// Descarga el .nupkg de Chocolatey y extrae el instalador embebido.
pub fn download_choco_nupkg(name: &str, version: &str) -> Result<std::path::PathBuf> {
    let dir = crate::paths::choco_cache_dir();
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("{name}.{version}.nupkg"));
    if !dest.is_file() {
        crate::http::download_to(&choco::nupkg_url(name, version), &dest)?;
    }
    Ok(dest)
}

/// Extrae un .nupkg en un directorio y devuelve la lista de archivos extraídos.
pub fn extract_nupkg(nupkg: &std::path::Path, dest_dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(dest_dir)?;
    let file = std::fs::File::open(nupkg)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| WrenchError::msg(format!("nupkg inválido ({}): {e}", nupkg.display())))?;
    let mut files = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| WrenchError::msg(format!("Error leyendo nupkg: {e}")))?;
        let Some(name) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dest_dir.join(&name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out_file = std::fs::File::create(&out_path)?;
        std::io::copy(&mut entry, &mut out_file)?;
        files.push(out_path);
    }
    Ok(files)
}
