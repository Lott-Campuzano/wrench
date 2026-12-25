use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use wrench::commands;
use wrench::error::{Result, WrenchError};
use wrench::registry;
use wrench::selfmanage;

#[derive(Debug, Parser)]
#[command(
    name = "wrench",
    version,
    about = "Wrench — instalador y gestor de paquetes multi-ecosistema (APT, pacman, Homebrew, Chocolatey) con capas de compatibilidad para Windows, Linux y macOS",
    long_about = None,
    propagate_version = true
)]
struct Cli {
    /// Emite la salida en JSON (cuando el subcomando lo admite).
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Lista las recetas auditadas disponibles en el registry.
    List,
    /// Diagnostica runtimes, herramientas, validez del registry y capas de compatibilidad.
    Doctor,
    /// Instala una receta del registry o, si no existe como receta, un paquete de una fuente.
    #[command(disable_version_flag = true)]
    Install(InstallArgs),
    /// Desinstala un paquete instalado por Wrench o una receta instalada.
    #[command(alias = "uninstall")]
    Remove(RemoveArgs),
    /// Gestión de paquetes de las fuentes soportadas (APT, pacman, Homebrew, Chocolatey).
    Pkg {
        #[command(subcommand)]
        command: PkgCommands,
    },
    /// Muestra las fuentes soportadas y sus backends.
    Sources,
    /// Muestra el estado de los runtimes y capas de compatibilidad en este host.
    Runtimes,
    /// Gestión del propio Wrench (desinstalación completa sin dejar rastro).
    #[command(name = "self")]
    SelfManage {
        #[command(subcommand)]
        command: SelfCommands,
    },
}

#[derive(Debug, Subcommand)]
enum SelfCommands {
    /// Desinstala Wrench por completo: binario, PATH, paquetes, entornos, recetas, estado, datos y caché.
    Uninstall {
        /// No pide confirmación interactiva.
        #[arg(long)]
        yes: bool,
        /// Muestra el plan de desinstalación sin modificar el sistema.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
struct InstallArgs {
    /// Receta (p. ej. nostalgia) o paquete (p. ej. apt:git, brew:jq, choco:7zip).
    target: String,
    /// Stack para recetas que lo admiten: react | vanilla.
    #[arg(long)]
    stack: Option<String>,
    /// Directorio destino para recetas (por defecto el directorio actual).
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Fuente del paquete: apt | pacman | brew | choco.
    #[arg(long)]
    source: Option<String>,
    /// Versión concreta a instalar (solo canales estables).
    #[arg(long)]
    version: Option<String>,
    /// Backend de ejecución: auto | native | wine | proton | wsl | container | wsm | wsm-linux | lsm | darling.
    #[arg(long)]
    backend: Option<String>,
    /// Pasa /S a instaladores .exe ejecutados con Wine/Proton.
    #[arg(long)]
    silent: bool,
    /// Muestra el plan sin ejecutar ni modificar el estado.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Args)]
struct RemoveArgs {
    /// Paquete (p. ej. apt:git, git) o receta instalada (p. ej. nostalgia).
    name: String,
    /// Fuente del paquete: apt | pacman | brew | choco.
    #[arg(long)]
    source: Option<String>,
    /// Desinstala solo el paquete indicado y conserva el entorno compartido.
    #[arg(long, conflicts_with = "environment")]
    package_only: bool,
    /// Desinstala el paquete y todo el entorno de paquetes y dependencias creadas por Wrench.
    #[arg(long, conflicts_with = "package_only")]
    environment: bool,
    /// Permite eliminar también los paquetes que dependen del entorno seleccionado.
    #[arg(long)]
    force: bool,
    /// Muestra el plan de desinstalación sin ejecutar ni modificar el estado.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Subcommand)]
enum PkgCommands {
    /// Busca paquetes estables en una o varias fuentes.
    Search {
        query: String,
        /// Fuente(s): apt, pacman, brew, choco (coma-separadas; por defecto todas).
        #[arg(long)]
        source: Option<String>,
        /// Backend para consultas nativas/remotas: auto | native | wsl | container | ...
        #[arg(long)]
        backend: Option<String>,
        /// Número máximo de resultados por fuente.
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Muestra información detallada de un paquete.
    Info {
        name: String,
        #[arg(long)]
        source: Option<String>,
    },
    /// Instala un paquete de una fuente en el entorno/backend adecuado.
    #[command(disable_version_flag = true)]
    Install {
        name: String,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        backend: Option<String>,
        #[arg(long)]
        silent: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Desinstala un paquete instalado por Wrench; pregunta o acepta si quitar solo el paquete o todo el entorno.
    #[command(alias = "uninstall")]
    Remove {
        name: String,
        #[arg(long)]
        source: Option<String>,
        #[arg(long, conflicts_with = "environment")]
        package_only: bool,
        #[arg(long, conflicts_with = "package_only")]
        environment: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Lista los paquetes, entornos y recetas registrados por Wrench.
    List,
    /// Actualiza los metadatos de las fuentes seleccionadas.
    Update {
        /// Fuente(s): apt, pacman, brew, choco (coma-separadas; por defecto todas).
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        backend: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Ejecuta un comando dentro de un backend (nativo, WSL, contenedor o Wine).
    Exec {
        /// Fuente cuyo backend se usará: apt | pacman | brew | choco.
        source: String,
        #[arg(long)]
        backend: Option<String>,
        /// Comando y argumentos a ejecutar después de `--`.
        #[arg(last = true, required = true, num_args = 1.., allow_hyphen_values = true)]
        command: Vec<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("[wrench] Error: {err}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let json = cli.json;
    match cli.command {
        Commands::List => {
            commands::list_recipes(json)?;
            Ok(())
        }
        Commands::Doctor => {
            let report = commands::doctor(json);
            if !report.ok {
                std::process::exit(1);
            }
            Ok(())
        }
        Commands::Sources => commands::sources_status(json),
        Commands::Runtimes => commands::runtimes_status(json),
        Commands::Install(args) => {
            let recipes = registry::load_recipes_or_err(None)?;
            let is_recipe = registry::find_recipe(&recipes, &args.target).is_some();
            let has_pkg_flags = args.source.is_some()
                || args.version.is_some()
                || args.backend.is_some()
                || args.silent;
            if is_recipe && !has_pkg_flags {
                commands::install_recipe(
                    &args.target,
                    args.stack.as_deref(),
                    args.dir.as_deref(),
                    args.dry_run,
                    json,
                )?;
                return Ok(());
            }
            // Si el objetivo es una receta conocida con flags de paquete explícitos,
            // se respeta la intención de instalar el paquete de la fuente.
            // Si no es receta, se intenta como paquete; si falla, se informa el error de paquete.
            match commands::pkg_install(
                &args.target,
                args.source.as_deref(),
                args.version.as_deref(),
                args.backend.as_deref(),
                args.dry_run,
                args.silent,
                json,
            ) {
                Ok(_) => Ok(()),
                Err(pkg_err) => {
                    if !is_recipe && args.source.is_none() && args.version.is_none() && args.backend.is_none() {
                        Err(WrenchError::not_found(format!(
                            "Receta '{}' no encontrada en el registry y paquete no disponible: {pkg_err}",
                            args.target
                        )))
                    } else {
                        Err(pkg_err)
                    }
                }
            }
        }
        Commands::Remove(args) => commands::remove_top_level(
            &args.name,
            args.source.as_deref(),
            args.environment,
            args.package_only,
            args.force,
            args.dry_run,
            json,
        ),
        Commands::Pkg { command } => match command {
            PkgCommands::Search {
                query,
                source,
                backend,
                limit,
            } => {
                commands::pkg_search(
                    &query,
                    source.as_deref(),
                    backend.as_deref(),
                    limit,
                    json,
                )?;
                Ok(())
            }
            PkgCommands::Info { name, source } => {
                commands::pkg_info(&name, source.as_deref(), json)?;
                Ok(())
            }
            PkgCommands::Install {
                name,
                source,
                version,
                backend,
                silent,
                dry_run,
            } => {
                commands::pkg_install(
                    &name,
                    source.as_deref(),
                    version.as_deref(),
                    backend.as_deref(),
                    dry_run,
                    silent,
                    json,
                )?;
                Ok(())
            }
            PkgCommands::Remove {
                name,
                source,
                package_only,
                environment,
                force,
                dry_run,
            } => {
                commands::pkg_remove(
                    &name,
                    source.as_deref(),
                    environment,
                    package_only,
                    force,
                    dry_run,
                    json,
                )?;
                Ok(())
            }
            PkgCommands::List => {
                commands::pkg_list(json)?;
                Ok(())
            }
            PkgCommands::Update {
                source,
                backend,
                dry_run,
            } => commands::pkg_update(source.as_deref(), backend.as_deref(), dry_run, json),
            PkgCommands::Exec {
                source,
                backend,
                command,
            } => commands::pkg_exec(&source, backend.as_deref(), &command, json),
        },
        Commands::SelfManage { command } => match command {
            SelfCommands::Uninstall { yes, dry_run } => {
                selfmanage::uninstall_cli(selfmanage::UninstallOptions {
                    yes,
                    dry_run,
                    json_output: json,
                    from_installer: false,
                    install_dir_override: None,
                })?;
                Ok(())
            }
        },
    }
}
