//! Wrench — gestor de paquetes e instalador multi-ecosistema en Rust.
//!
//! Fuentes soportadas (solo canales estables): APT, pacman, Homebrew y Chocolatey.
//! Capas de compatibilidad: Wine, Proton/umu, WSL, contenedores, WSM, WSML, LSM y Darling.

pub mod backend;
pub mod commands;
pub mod error;
pub mod http;
pub mod paths;
pub mod platform;
pub mod preflight;
pub mod registry;
pub mod runtime;
pub mod selfmanage;
pub mod sources;
pub mod stacks;
pub mod state;
pub mod util;
