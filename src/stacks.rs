use std::io::{IsTerminal, Write};

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NostalgiaStackId {
    React,
    Vanilla,
}

impl NostalgiaStackId {
    pub fn as_str(&self) -> &'static str {
        match self {
            NostalgiaStackId::React => "react",
            NostalgiaStackId::Vanilla => "vanilla",
        }
    }
}

pub struct StackChoiceInfo {
    pub id: NostalgiaStackId,
    pub label: &'static str,
    pub packages: &'static [&'static str],
    pub motion_notice: &'static str,
}

pub fn stack_info(id: NostalgiaStackId) -> StackChoiceInfo {
    match id {
        NostalgiaStackId::React => StackChoiceInfo {
            id,
            label: "React / Next.js / Vite (`react-nostalgia` + Audaz + Nostalgia Tailwind Engine)",
            packages: &[
                "@lott-campuzano/nostalgia-ui",
                "@lott-campuzano/react-nostalgia",
            ],
            motion_notice:
                "Incluye Audaz (reemplaza Framer Motion) y Nostalgia Tailwind Engine (reemplaza tailwindcss) integrados sin dependencias externas.",
        },
        NostalgiaStackId::Vanilla => StackChoiceInfo {
            id,
            label: "HTML / CSS por capas / JS vanilla sin React (`nostalgia-css` + Audaz + Tailwind JIT)",
            packages: &[
                "@lott-campuzano/nostalgia-ui",
                "@lott-campuzano/nostalgia-css",
            ],
            motion_notice:
                "Sin React ni dependencias externas; incluye CSS por capas, runtime vanilla, Audaz y Nostalgia Tailwind Engine JIT.",
        },
    }
}

pub fn normalize_stack_flag(raw: Option<&str>) -> Option<NostalgiaStackId> {
    let raw = raw?;
    let key = raw.trim().to_lowercase();
    match key.as_str() {
        "react" | "next" | "nextjs" | "react-nostalgia" => Some(NostalgiaStackId::React),
        "vanilla" | "html" | "css" | "nostalgia-css" => Some(NostalgiaStackId::Vanilla),
        _ => None,
    }
}

/// Selector React vs. vanilla: usa el flag explícito; si la entrada es TTY
/// pregunta; en modo no interactivo usa `vanilla` por defecto.
pub fn select_target_stack(
    explicit_flag: Option<&str>,
    non_interactive_default: NostalgiaStackId,
) -> Result<StackChoiceInfo> {
    if let Some(id) = normalize_stack_flag(explicit_flag) {
        return Ok(stack_info(id));
    }
    if explicit_flag.is_some() {
        return Err(crate::error::WrenchError::msg(format!(
            "Stack desconocido: '{}'. Usa --stack react o --stack vanilla.",
            explicit_flag.unwrap_or_default()
        )));
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Ok(stack_info(non_interactive_default));
    }

    let react = stack_info(NostalgiaStackId::React);
    let vanilla = stack_info(NostalgiaStackId::Vanilla);
    println!("\nSelecciona el stack de destino para Nostalgia UI:");
    println!("  1) {}", react.label);
    println!("     {}", react.motion_notice);
    println!("  2) {}", vanilla.label);
    println!("     {}", vanilla.motion_notice);
    print!("\nElige [1 = react, 2 = vanilla] (por defecto 2): ");
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return Ok(vanilla);
    }
    let trimmed = answer.trim().to_lowercase();
    if trimmed == "1" || trimmed.starts_with('r') {
        Ok(react)
    } else {
        Ok(vanilla)
    }
}
