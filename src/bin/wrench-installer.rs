use std::io::{IsTerminal, Write};
use std::path::PathBuf;

use clap::Parser;

use wrench::selfmanage;

/// Binario de Wrench embebido en el instalador por `build.rs`.
const EMBEDDED_WRENCH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded-wrench.bin"));

#[derive(Debug, Parser)]
#[command(
    name = "wrench-installer",
    version,
    about = "Instalador ejecutable de Wrench: instala el binario embebido, configura el PATH y verifica que funcione",
    long_about = None
)]
struct InstallerCli {
    /// Directorio donde instalar Wrench (por defecto: datos locales del usuario).
    #[arg(long, alias = "dir", value_name = "DIRECTORIO")]
    install_dir: Option<PathBuf>,

    /// Muestra el plan sin copiar archivos ni modificar el PATH.
    #[arg(long)]
    dry_run: bool,

    /// Emite el resultado en JSON.
    #[arg(long)]
    json: bool,

    /// No espera Enter al abrirse sin argumentos (útil para automatización).
    #[arg(long, hide = true)]
    no_pause: bool,
}

fn pause_if_opened(no_pause: bool) {
    if no_pause {
        return;
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return;
    }
    print!("\nPresiona Enter para cerrar...");
    let _ = stdout.lock().flush();
    let mut line = String::new();
    let _ = stdin.read_line(&mut line);
}

fn main() {
    let opened_without_args = std::env::args_os().len() == 1;
    let cli = match InstallerCli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let code = err.exit_code();
            let _ = err.print();
            if opened_without_args {
                std::process::exit(code);
            }
            std::process::exit(code);
        }
    };

    let result = if EMBEDDED_WRENCH.is_empty() {
        Err(wrench::error::WrenchError::msg(
            "Este instalador no contiene el binario de Wrench embebido. Descarga el instalador oficial del release o compílalo con WRENCH_EMBED_BIN apuntando al binario base.",
        ))
    } else {
        let source = format!(
            "instalador ejecutable con Wrench {} embebido",
            env!("CARGO_PKG_VERSION")
        );
        selfmanage::install_wrench(
            EMBEDDED_WRENCH,
            &source,
            cli.install_dir.as_deref(),
            cli.dry_run,
        )
        .and_then(|report| selfmanage::print_install_report(&report, cli.json))
    };

    if let Err(err) = result {
        eprintln!("[wrench-installer] Error: {err}");
        if opened_without_args {
            pause_if_opened(cli.no_pause);
        }
        std::process::exit(1);
    }

    if opened_without_args {
        pause_if_opened(cli.no_pause);
    }
}
