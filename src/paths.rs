use std::path::PathBuf;

/// Raíz de caché de Wrench (`WRENCH_CACHE_DIR` > caché del sistema / `wrench`).
pub fn cache_root() -> PathBuf {
    if let Ok(dir) = std::env::var("WRENCH_CACHE_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Some(dir) = dirs::cache_dir() {
        return dir.join("wrench");
    }
    std::env::temp_dir().join("wrench-cache")
}

/// Raíz de datos de Wrench (`WRENCH_DATA_DIR` > datos del sistema / `wrench`).
pub fn data_root() -> PathBuf {
    if let Ok(dir) = std::env::var("WRENCH_DATA_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Some(dir) = dirs::data_dir() {
        return dir.join("wrench");
    }
    home_dir().join(".wrench")
}

pub fn home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile);
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn cache_subdir(name: &str) -> PathBuf {
    cache_root().join(name)
}

pub fn downloads_dir() -> PathBuf {
    cache_subdir("downloads")
}

pub fn choco_cache_dir() -> PathBuf {
    cache_subdir("choco")
}

/// Prefijo Wine por defecto (`WINEPREFIX` > datos de Wrench / wineprefix).
pub fn default_wine_prefix() -> PathBuf {
    if let Ok(p) = std::env::var("WINEPREFIX") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    data_root().join("wineprefix")
}

/// Prefijo Proton por defecto.
pub fn default_proton_prefix() -> PathBuf {
    if let Ok(p) = std::env::var("STEAM_COMPAT_DATA_PATH") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    data_root().join("proton-prefix")
}
