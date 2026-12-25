use crate::error::{Result, WrenchError};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

pub const USER_AGENT: &str = concat!(
    "wrench/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Lott-Campuzano/wrench)"
);

fn agent(read_timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(read_timeout_secs))
        .user_agent(USER_AGENT)
        .build()
}

fn map_err(url: &str, err: ureq::Error) -> WrenchError {
    match err {
        ureq::Error::Status(code, _) => {
            WrenchError::Http(format!("HTTP {code} al solicitar {url}"))
        }
        ureq::Error::Transport(t) => {
            WrenchError::Http(format!("Error de red al solicitar {url}: {t}"))
        }
    }
}

/// Descarga una URL y devuelve el cuerpo como texto UTF-8.
pub fn get_string(url: &str) -> Result<String> {
    let response = agent(60).get(url).call().map_err(|e| map_err(url, e))?;
    let mut body = String::new();
    response
        .into_reader()
        .read_to_string(&mut body)
        .map_err(|e| WrenchError::Http(format!("No se pudo leer la respuesta de {url}: {e}")))?;
    Ok(body)
}

/// Descarga una URL a un archivo (escritura atómica vía archivo temporal).
pub fn download_to(url: &str, dest: &Path) -> Result<u64> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let response = agent(300).get(url).call().map_err(|e| map_err(url, e))?;
    let tmp = dest.with_extension(format!(
        "{}.part",
        dest.extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| "tmp".to_string())
    ));
    let mut file = File::create(&tmp)?;
    let mut reader = response.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| WrenchError::Http(format!("Error descargando {url}: {e}")))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        total += n as u64;
    }
    file.flush()?;
    drop(file);
    if dest.exists() {
        std::fs::remove_file(dest)?;
    }
    std::fs::rename(&tmp, dest)?;
    Ok(total)
}

/// Percent-encoding simple para componentes de query.
pub fn url_encode_component(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
