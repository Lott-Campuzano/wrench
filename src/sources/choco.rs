use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::{Result, WrenchError};
use crate::http::get_string;
use crate::sources::SourceCommand;
use crate::sources::model::{
    version_looks_prerelease, PackageFormat, PackageInfo, SourceId,
};
use crate::util::which;

pub const CHOCO_API_BASE: &str = "https://community.chocolatey.org/api/v2";
pub const CHOCO_FEED: &str = "https://community.chocolatey.org/api/v2/";

pub fn available_native() -> bool {
    which(&["choco"]).is_some()
}

pub fn update_cmd() -> SourceCommand {
    SourceCommand::new(
        "choco",
        vec!["upgrade".into(), "all".into(), "-y".into(), "--no-progress".into()],
    )
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

fn odata_escape(value: &str) -> String {
    value.replace('\'', "''")
}

pub fn search_cmd(query: &str) -> SourceCommand {
    SourceCommand::new(
        "choco",
        vec![
            "search".into(),
            query.to_string(),
            "--limit-output".into(),
            "--no-progress".into(),
        ],
    )
}

pub fn exact_search_cmd(name: &str) -> SourceCommand {
    SourceCommand::new(
        "choco",
        vec![
            "search".into(),
            name.to_string(),
            "--exact".into(),
            "--limit-output".into(),
            "--no-progress".into(),
        ],
    )
}

/// Parsea líneas `nombre|versión` de Chocolatey y filtra versiones preliminares.
pub fn parse_native_search(output: &str, limit: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in output.lines() {
        if out.len() >= limit {
            break;
        }
        let Some((name, version)) = line.trim().split_once('|') else {
            continue;
        };
        let name = name.trim();
        let version = version.trim();
        if name.is_empty() || version.is_empty() || !valid_name(name) {
            continue;
        }
        if version_looks_prerelease(version) {
            continue;
        }
        if out.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            continue;
        }
        out.push((name.to_string(), version.to_string()));
    }
    out
}

pub fn install_cmd(name: &str, version: Option<&str>) -> SourceCommand {
    let mut args = vec![
        "install".to_string(),
        name.to_string(),
        "-y".to_string(),
        "--no-progress".to_string(),
    ];
    if let Some(v) = version {
        if !v.trim().is_empty() {
            args.push(format!("--version={}", v.trim()));
        }
    }
    SourceCommand::new("choco", args)
}

pub fn remove_cmd(name: &str) -> SourceCommand {
    SourceCommand::new(
        "choco",
        vec![
            "uninstall".into(),
            name.to_string(),
            "-y".to_string(),
            "--no-progress".into(),
        ],
    )
}

// ---------------------------------------------------------------------------
// Chocolatey community feed (OData v2, XML Atom)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChocoEntry {
    pub id: String,
    pub version: String,
    pub title: String,
    pub description: String,
    pub summary: String,
    pub project_url: Option<String>,
    pub download_url: Option<String>,
}

impl ChocoEntry {
    pub fn to_package(&self) -> PackageInfo {
        let description = if !self.description.trim().is_empty() {
            self.description.trim().to_string()
        } else if !self.summary.trim().is_empty() {
            self.summary.trim().to_string()
        } else {
            self.title.trim().to_string()
        };
        PackageInfo {
            source: SourceId::Choco,
            name: self.id.clone(),
            version: self.version.clone(),
            description: shorten(&description, 240),
            channel: "stable".to_string(),
            origin: SourceId::Choco.origin_os(),
            format: PackageFormat::System,
            homepage: self
                .project_url
                .clone()
                .filter(|u| !u.trim().is_empty()),
        }
    }
}

fn shorten(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        one_line
    } else {
        let mut out: String = one_line.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[derive(Default)]
struct EntryBuilder {
    entry: ChocoEntry,
    field: Option<String>,
    text: String,
    atom_id: String,
}

fn extract_id_from_atom_id(atom_id: &str) -> Option<String> {
    let start = atom_id.find("Id='")? + 4;
    let rest = &atom_id[start..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn finish_field(builder: &mut EntryBuilder) {
    let Some(field) = builder.field.take() else {
        return;
    };
    let text = std::mem::take(&mut builder.text);
    let trimmed = text.trim().to_string();
    match field.as_str() {
        "Id" => builder.entry.id = trimmed,
        "__atom_id" => builder.atom_id.push_str(&trimmed),
        "Version" => builder.entry.version = trimmed,
        "Title" => builder.entry.title = trimmed,
        "Description" => builder.entry.description = trimmed,
        "Summary" => builder.entry.summary = trimmed,
        "ProjectUrl" => {
            if !trimmed.is_empty() {
                builder.entry.project_url = Some(trimmed);
            }
        }
        _ => {}
    }
}

/// Parsea un feed Atom/OData de Chocolatey.
pub fn parse_odata_feed(xml: &str) -> Vec<ChocoEntry> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf: Vec<u8> = Vec::new();
    let mut entries: Vec<ChocoEntry> = Vec::new();
    let mut current: Option<EntryBuilder> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if local == "entry" {
                    current = Some(EntryBuilder::default());
                } else if let Some(builder) = current.as_mut() {
                    if local == "content" {
                        for attr in e.attributes().flatten() {
                            if attr.key.local_name().as_ref() == b"src" {
                                if let Ok(v) = attr.unescape_value() {
                                    builder.entry.download_url = Some(v.to_string());
                                }
                            }
                        }
                    } else if matches!(
                        local.as_str(),
                        "Id" | "Version" | "Title" | "Description" | "Summary" | "ProjectUrl"
                    ) {
                        finish_field(builder);
                        builder.field = Some(local);
                        builder.text.clear();
                    } else if local == "id" {
                        // <id> de Atom a nivel de entrada (contiene Id='...').
                        finish_field(builder);
                        builder.field = Some("__atom_id".to_string());
                        builder.text.clear();
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if let Some(builder) = current.as_mut() {
                    let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    if local == "content" {
                        for attr in e.attributes().flatten() {
                            if attr.key.local_name().as_ref() == b"src" {
                                if let Ok(v) = attr.unescape_value() {
                                    builder.entry.download_url = Some(v.to_string());
                                }
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(builder) = current.as_mut() {
                    if builder.field.is_some() {
                        if let Ok(text) = t.unescape() {
                            builder.text.push_str(&text);
                        }
                    }
                }
            }
            Ok(Event::CData(t)) => {
                if let Some(builder) = current.as_mut() {
                    if builder.field.is_some() {
                        builder.text.push_str(&String::from_utf8_lossy(t.as_ref()));
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if local == "entry" {
                    if let Some(mut builder) = current.take() {
                        finish_field(&mut builder);
                        if builder.entry.id.is_empty() {
                            if let Some(id) = extract_id_from_atom_id(&builder.atom_id) {
                                builder.entry.id = id;
                            }
                        }
                        if !builder.entry.id.is_empty() && !builder.entry.version.is_empty() {
                            entries.push(builder.entry);
                        }
                    }
                } else if let Some(builder) = current.as_mut() {
                    if builder.field.as_deref() == Some(local.as_str()) {
                        finish_field(builder);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    entries
}

/// Busca en el feed de la comunidad de Chocolatey (canal estable: sin prerelease).
pub fn remote_search(query: &str, limit: usize) -> Result<Vec<PackageInfo>> {
    let q = odata_escape(query.trim());
    let url = format!(
        "{CHOCO_FEED}Search()?searchTerm='{q}'&includePrerelease=false&$top={}",
        limit.max(1)
    );
    let xml = get_string(&url)?;
    let mut out: Vec<PackageInfo> = Vec::new();
    for entry in parse_odata_feed(&xml) {
        if version_looks_prerelease(&entry.version) {
            continue;
        }
        if !valid_name(&entry.id) {
            continue;
        }
        if out.iter().any(|p| p.name.eq_ignore_ascii_case(&entry.id)) {
            continue;
        }
        out.push(entry.to_package());
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Obtiene la última versión estable de un paquete del feed de Chocolatey.
pub fn remote_info(name: &str) -> Result<Option<ChocoEntry>> {
    if !valid_name(name) {
        return Err(WrenchError::msg(format!(
            "Nombre de paquete Chocolatey inválido: '{name}'"
        )));
    }
    let escaped = odata_escape(name);
    let url = format!(
        "{CHOCO_FEED}FindPackagesById()?id='{escaped}'&$top=25"
    );
    let xml = get_string(&url)?;
    let entries = parse_odata_feed(&xml);
    let found = entries
        .iter()
        .filter(|e| e.id.eq_ignore_ascii_case(name))
        .filter(|e| !version_looks_prerelease(&e.version))
        .max_by(|a, b| compare_versions(&a.version, &b.version))
        .cloned();
    if found.is_some() {
        return Ok(found);
    }
    // Respaldo: Search() y filtro exacto por id.
    let search_url = format!(
        "{CHOCO_FEED}Search()?searchTerm='{escaped}'&includePrerelease=false&$top=25"
    );
    let xml = get_string(&search_url)?;
    let entries = parse_odata_feed(&xml);
    Ok(entries
        .into_iter()
        .filter(|e| e.id.eq_ignore_ascii_case(name))
        .filter(|e| !version_looks_prerelease(&e.version))
        .max_by(|a, b| compare_versions(&a.version, &b.version)))
}

/// Comparación de versiones numéricas por segmentos (suficiente para ordenar Chocolatey).
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<i64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<i64>().unwrap_or(0))
            .collect()
    };
    let (pa, pb) = (parse(a), parse(b));
    for i in 0..pa.len().max(pb.len()) {
        let x = pa.get(i).copied().unwrap_or(0);
        let y = pb.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    a.cmp(b)
}

pub fn nupkg_url(name: &str, version: &str) -> String {
    format!("{CHOCO_API_BASE}/package/{name}/{version}")
}
