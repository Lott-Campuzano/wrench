use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::error::{Result, WrenchError};

/// Comando host parametrizado (sin interpolación de shell).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            display: None,
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn with_display(mut self, display: impl Into<String>) -> Self {
        self.display = Some(display.into());
        self
    }

    /// Render legible del comando (solo para mostrar; no se ejecuta mediante shell).
    pub fn render(&self) -> String {
        if let Some(display) = &self.display {
            return display.clone();
        }
        let mut out = String::new();
        for (k, v) in &self.env {
            out.push_str(&format!("{k}={} ", quote_arg(v)));
        }
        out.push_str(&quote_arg(&self.program));
        for a in &self.args {
            out.push(' ');
            out.push_str(&quote_arg(a));
        }
        out
    }
}

/// Comando a nivel de fuente (programa + args que se ejecutan dentro del entorno
/// nativo, WSL o contenedor según el backend).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub elevated: bool,
}

impl SourceCommand {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            elevated: false,
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn elevated(mut self) -> Self {
        self.elevated = true;
        self
    }

    pub fn to_spec(&self) -> CommandSpec {
        CommandSpec {
            program: self.program.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            display: None,
        }
    }
}

/// Permite que `capture_command` acepte tanto `CommandSpec` como `SourceCommand`.
pub trait Capturable {
    fn capture_spec(&self) -> CommandSpec;
}

impl Capturable for CommandSpec {
    fn capture_spec(&self) -> CommandSpec {
        self.clone()
    }
}

impl Capturable for SourceCommand {
    fn capture_spec(&self) -> CommandSpec {
        self.to_spec()
    }
}

pub fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    let simple = arg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.:/=@+%,~".contains(c));
    if simple {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Crea un `Command` ocultando la consola auxiliar en Windows.
pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Ejecuta un comando y devuelve stdout si termina con éxito.
pub fn run_capture(program: &str, args: &[String]) -> Option<String> {
    let out = hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

/// Ejecuta un comando y devuelve stdout como bytes si termina con éxito.
pub fn run_capture_bytes(program: &str, args: &[String]) -> Option<Vec<u8>> {
    let out = hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(out.stdout)
    } else {
        None
    }
}

/// Decodifica salida de herramientas de Windows que suelen usar UTF-16LE
/// (por ejemplo `wsl.exe -l -q`), con respaldo UTF-8.
pub fn decode_windows_text(bytes: &[u8]) -> String {
    let mut start = 0;
    if bytes.starts_with(&[0xFF, 0xFE]) {
        start = 2;
    }
    let sample = &bytes[start..bytes.len().min(start + 64)];
    let even_nuls = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    let pairs = sample.len() / 2;
    if pairs > 0 && even_nuls * 3 >= pairs * 2 {
        let units: Vec<u16> = bytes[start..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).to_string()
    }
}

/// Ejecuta un comando y devuelve stdout aunque el código de salida sea distinto de 0
/// (útil para `apt-cache policy`, que devuelve 0 aunque no encuentre el paquete).
pub fn run_capture_lossy(spec: &CommandSpec) -> Option<String> {
    let mut cmd = hidden_command(&spec.program);
    cmd.args(&spec.args).stdin(Stdio::null());
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let out = cmd.output().ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() || !stdout.is_empty() {
        Some(stdout)
    } else {
        None
    }
}

/// Ejecuta un comando y exige código de salida 0.
pub fn capture_command<T: Capturable + ?Sized>(input: &T) -> Result<String> {
    let owned = input.capture_spec();
    let spec = &owned;
    let mut cmd = hidden_command(&spec.program);
    cmd.args(&spec.args).stdin(Stdio::null());
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let out = cmd.output().map_err(|e| {
        WrenchError::msg(format!(
            "No se pudo ejecutar `{}`: {e}",
            spec.render()
        ))
    })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        Err(WrenchError::msg(format!(
            "El comando `{}` terminó con código {}. {}",
            spec.render(),
            out.status.code().unwrap_or(-1),
            detail
        )))
    }
}

/// Ejecuta un comando heredando la consola (instalaciones interactivas).
pub fn run_streaming(spec: &CommandSpec) -> Result<()> {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let status = cmd.status().map_err(|e| {
        WrenchError::msg(format!(
            "No se pudo ejecutar `{}`: {e}",
            spec.render()
        ))
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(WrenchError::msg(format!(
            "El comando `{}` terminó con código {}.",
            spec.render(),
            status.code().unwrap_or(-1)
        )))
    }
}

/// Busca la primera ruta existente entre varios nombres en PATH.
pub fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
    for name in names {
        let candidate_name = name.to_string();
        let exts: Vec<String> = if cfg!(windows) && !has_windows_extension(&candidate_name) {
            let pathext =
                std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
            let mut list = vec![String::new()];
            for ext in pathext.split(';') {
                let ext = ext.trim();
                if !ext.is_empty() {
                    list.push(ext.to_ascii_lowercase());
                }
            }
            list
        } else {
            vec![String::new()]
        };
        for dir in &dirs {
            for ext in &exts {
                let candidate = dir.join(format!("{candidate_name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn has_windows_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".exe", ".cmd", ".bat", ".com", ".ps1"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn which(names: &[&str]) -> Option<String> {
    find_in_path(names).map(|p| p.to_string_lossy().to_string())
}

#[cfg(unix)]
pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

#[cfg(not(unix))]
pub fn is_root() -> bool {
    false
}

/// Comprueba si un directorio contiene un ejecutable concreto.
pub fn dir_contains(dir: &std::path::Path, names: &[&str]) -> Option<PathBuf> {
    for name in names {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Busca un ejecutable en una lista de directorios (no usa PATH).
pub fn find_in_dirs(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for dir in dirs {
        if let Some(p) = dir_contains(dir, names) {
            return Some(p);
        }
    }
    None
}
