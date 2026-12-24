use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use wrench::backend::Backend;
use wrench::commands;
use wrench::platform::HostOs;
use wrench::registry;
use wrench::sources::model::{
    version_looks_prerelease, PackageFormat, SourceId,
};
use wrench::sources::{apt, brew, choco, pacman};
use wrench::stacks::{normalize_stack_flag, NostalgiaStackId};
use wrench::state::{
    self, EnvironmentRecord, PackageRecord, RecipeRecord, State,
};

/// Las pruebas que tocan `WRENCH_STATE_FILE` se serializan para no pisarse.
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn noop_recipe_deps() {
    // Helper para mantener el import de RecipeRecord usado si cambia el fixture.
    let _ = RecipeRecord {
        id: "x".into(),
        name: "x".into(),
        target_dir: ".".into(),
        stack: None,
        created_dirs: Vec::new(),
        installed_at: 0,
    };
}

#[test]
fn registry_contains_five_valid_audited_recipes() {
    let load = registry::load_embedded();
    assert!(load.schema_present);
    assert!(load.errors.is_empty(), "errores: {:?}", load.errors);
    assert_eq!(load.recipes.len(), 5);

    let recipes = registry::load_recipes_or_err(None).expect("registry embebido válido");
    let ids: Vec<&str> = recipes.iter().map(|r| r.id.as_str()).collect();
    for id in [
        "nostalgia",
        "behemoth",
        "mini-cloud",
        "openmax",
        "oc-1-studio",
    ] {
        assert!(ids.contains(&id), "falta receta {id}");
    }

    let openmax = registry::find_recipe(&recipes, "openmax").expect("openmax");
    assert_eq!(openmax.default_branch, "master", "OpenMAX usa rama master");
    assert!(openmax.repository.contains("Lott-Campuzano/OpenMAX"));

    let oc1 = registry::find_recipe(&recipes, "oc-1-studio").expect("oc-1-studio");
    assert!(oc1.repository.contains("Lott-Campuzano/oc1-studio"));

    let minicloud = registry::find_recipe(&recipes, "mini-cloud").expect("mini-cloud");
    assert!(minicloud
        .requires
        .iter()
        .any(|req| req.tool.as_str() == "php-pdo_sqlite"));
}

#[test]
fn stack_selector_prefers_react_or_vanilla_plan_without_side_effects() {
    assert_eq!(
        normalize_stack_flag(Some("react")),
        Some(NostalgiaStackId::React)
    );
    assert_eq!(
        normalize_stack_flag(Some("VANILLA")),
        Some(NostalgiaStackId::Vanilla)
    );
    assert_eq!(normalize_stack_flag(Some("otro")), None);

    let dir: PathBuf = std::env::temp_dir().join("wrench-test-nonexistent-stack-dir");
    assert!(!dir.exists());

    let react = commands::install_recipe(
        "nostalgia",
        Some("react"),
        Some(&dir),
        true,
        true,
    )
    .expect("plan react");
    assert_eq!(react.stack.as_deref(), Some("react"));
    let joined = |r: &commands::RecipeInstallResult| -> Vec<String> {
        r.planned_steps
            .iter()
            .map(|s| format!("{} {}", s.command, s.args.join(" ")))
            .collect()
    };
    let react_lines = joined(&react);
    for needle in [
        "Lott-Campuzano/nostalgia-ui.git",
        "audaz-engine.test.ts",
        "tailwind-engine.test.ts",
        "packages/react-nostalgia",
    ] {
        assert!(
            react_lines.iter().any(|l| l.contains(needle)),
            "react plan sin {needle}: {react_lines:?}"
        );
    }

    let vanilla = commands::install_recipe(
        "nostalgia",
        Some("vanilla"),
        Some(&dir),
        true,
        true,
    )
    .expect("plan vanilla");
    assert_eq!(vanilla.stack.as_deref(), Some("vanilla"));
    let vanilla_lines = joined(&vanilla);
    for needle in [
        "Lott-Campuzano/nostalgia-ui.git",
        "tailwind-engine.test.ts",
        "packages/nostalgia-css",
    ] {
        assert!(
            vanilla_lines.iter().any(|l| l.contains(needle)),
            "vanilla plan sin {needle}: {vanilla_lines:?}"
        );
    }
    assert!(
        !vanilla_lines.iter().any(|l| l.contains("packages/react-nostalgia")),
        "el plan vanilla no debe incluir React"
    );
    assert!(!dir.exists(), "dry-run no debe crear directorios");
}

#[test]
fn doctor_reports_valid_registry_and_versioning_is_independent() {
    let report = commands::doctor(true);
    assert!(report.ok);
    assert!(report.schema_present);
    assert_eq!(report.recipes_count, 5);
    assert!(report.recipes_valid, "errores: {:?}", report.recipe_errors);

    let version = env!("CARGO_PKG_VERSION");
    assert!(
        !version.starts_with("3."),
        "wrench no debe heredar la versión 3.x de La Frecuencia (actual: {version})"
    );
}

#[test]
fn only_stable_channels_are_accepted() {
    // Prerelease común en las cuatro fuentes.
    for v in [
        "1.2.3-alpha.1",
        "1.2.3-beta2",
        "2.0.0-rc1",
        "2.0rc1",
        "1.0preview3",
        "3.0.0-dev",
        "0.10.0rc1-1",
        "v2rc",
        "2024.1-nightly.4",
    ] {
        assert!(version_looks_prerelease(v), "{v} debería ser prerelease");
    }
    for v in ["1.2.3", "2.39.5-0+deb12u2", "v1.4.2", "10.0.19045", "3.1.4-2"] {
        assert!(
            !version_looks_prerelease(v),
            "{v} es una versión estable"
        );
    }

    // APT: detecta la fuente inestable incluso con `***` alineado a 1 espacio.
    let policy = "\
git:
  Installed: 1:2.39.5-0+deb12u2
  Candidate: 1:2.39.5-0+deb12u2
  Version table:
 *** 1:2.39.5-0+deb12u2 500
        500 http://deb.debian.org/debian bookworm/main amd64 Packages
        100 /var/lib/dpkg/status

sid-pkg:
  Installed: (none)
  Candidate: 1.0-1
  Version table:
     1.0-1 500
        500 http://deb.debian.org/debian unstable/main amd64 Packages

rc-pkg:
  Installed: (none)
  Candidate: 2.0~rc1-1
  Version table:
     2.0~rc1-1 500
        500 http://deb.debian.org/debian bookworm/main amd64 Packages

ok-pkg:
  Installed: (none)
  Candidate: 3.1.4-2
  Version table:
     3.1.4-2 500
        500 https://deb.debian.org/debian bookworm/main amd64 Packages
";
    let parsed = apt::parse_policy(policy);
    assert!(parsed["git"].stable);
    assert_eq!(parsed["git"].candidate.as_deref(), Some("1:2.39.5-0+deb12u2"));
    assert!(!parsed["sid-pkg"].stable);
    assert!(parsed["sid-pkg"]
        .unstable_sources
        .iter()
        .any(|s| s.contains("unstable")));
    assert!(parsed["rc-pkg"].stable, "el canal es estable; la versión rc se filtra aparte");
    let rc_info = apt::candidate_to_info("rc-pkg", "", None, &parsed["rc-pkg"]).unwrap();
    assert!(!apt::is_stable(&rc_info));
    assert!(parsed["ok-pkg"].stable);
    assert!(apt::is_stable(
        &apt::candidate_to_info("ok-pkg", "", None, &parsed["ok-pkg"]).unwrap()
    ));

    // pacman: descarta repos testing/staging/unstable y versiones rc.
    assert!(!pacman::repo_is_stable("core-testing"));
    assert!(!pacman::repo_is_stable("extra-unstable"));
    assert!(pacman::repo_is_stable("core"));
    assert!(pacman::repo_is_stable("extra"));
    let pac_out = "\
core/git 2.45.2-1
    The fast distributed version control system
extra/neovim 0.10.0-1
    Vim-fork focused on extensibility
core-testing/git 2.46.0-1
    testing build
multilib/lib32-git 2.45.2-1
    lib32 build
extra/future 2.0rc1-1
    prerelease build
";
    let pkgs = pacman::parse_search(pac_out, 20);
    let names: Vec<&str> = pkgs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["git", "neovim", "lib32-git", "future"]);
    let stable_pkgs: Vec<&str> = pkgs
        .iter()
        .filter(|p| !version_looks_prerelease(&p.version))
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(stable_pkgs, vec!["git", "neovim", "lib32-git"]);

    let pac_info = "\
Repository      : core
Name            : git
Version         : 2.45.2-1
Description     : The fast distributed version control system
Architecture    : x86_64
URL             : https://git-scm.com/
";
    let raw = pacman::parse_info(pac_info).expect("info pacman");
    assert_eq!(raw.repo, "core");
    assert_eq!(raw.name, "git");
    assert_eq!(raw.homepage.as_deref(), Some("https://git-scm.com/"));

    // Homebrew: parsea JSON v2 y rechaza versiones prerelease.
    let brew_json = r#"{
      "formulae": [
        {"name": "jq", "desc": "JSON processor", "homepage": "https://jqlang.org/", "versions": {"stable": "1.7.1"}},
        {"name": "edge", "desc": "Edge", "versions": {"stable": "2.0.0-beta.1"}}
      ]
    }"#;
    let formulas = brew::parse_info(brew_json, wrench::sources::BrewKind::Formula);
    assert_eq!(formulas.len(), 1);
    assert_eq!(formulas[0].name, "jq");
    assert_eq!(formulas[0].version, "1.7.1");

    // Chocolatey: búsqueda nativa y feed OData.
    let native = "\
git|2.45.0
git.install|2.45.0
edge|2.0.0-beta
broken line
7zip|24.08
";
    let n = choco::parse_native_search(native, 10);
    assert_eq!(
        n,
        vec![
            ("git".to_string(), "2.45.0".to_string()),
            ("git.install".to_string(), "2.45.0".to_string()),
            ("7zip".to_string(), "24.08".to_string()),
        ]
    );

    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:d="http://schemas.microsoft.com/ado/2007/08/dataservices" xmlns:m="http://schemas.microsoft.com/ado/2007/08/dataservices/metadata">
  <entry>
    <id>https://community.chocolatey.org/api/v2/Packages(Id='git',Version='2.45.0')</id>
    <title type="text">git</title>
    <content type="application/zip" src="https://community.chocolatey.org/api/v2/package/git/2.45.0" />
    <m:properties>
      <d:Id>git</d:Id>
      <d:Version>2.45.0</d:Version>
      <d:Title>Git</d:Title>
      <d:Description>Distributed version control</d:Description>
      <d:ProjectUrl>https://git-scm.com</d:ProjectUrl>
    </m:properties>
  </entry>
  <entry>
    <id>https://community.chocolatey.org/api/v2/Packages(Id='git',Version='2.46.0-beta')</id>
    <title type="text">git</title>
    <content type="application/zip" src="https://community.chocolatey.org/api/v2/package/git/2.46.0-beta" />
    <m:properties>
      <d:Id>git</d:Id>
      <d:Version>2.46.0-beta</d:Version>
      <d:Title>Git</d:Title>
      <d:Description>Beta</d:Description>
    </m:properties>
  </entry>
</feed>"#;
    let entries = choco::parse_odata_feed(xml);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, "git");
    assert_eq!(entries[0].version, "2.45.0");
    assert_eq!(entries[0].title, "Git");
    assert_eq!(entries[0].description, "Distributed version control");
    assert_eq!(entries[0].project_url.as_deref(), Some("https://git-scm.com"));
    assert_eq!(
        entries[0].download_url.as_deref(),
        Some("https://community.chocolatey.org/api/v2/package/git/2.45.0")
    );
    let stable_entries: Vec<_> = entries
        .into_iter()
        .filter(|e| !version_looks_prerelease(&e.version))
        .collect();
    assert_eq!(stable_entries.len(), 1);
    assert_eq!(stable_entries[0].version, "2.45.0");
}

#[test]
fn backend_parse_and_host_support_matrix() {
    assert_eq!(Backend::parse("wsm-linux"), Some(Backend::WsmLinux));
    assert_eq!(Backend::parse("WSML"), Some(Backend::WsmLinux));
    assert_eq!(Backend::parse("container"), Some(Backend::Container));
    assert_eq!(Backend::parse("desconocido"), None);

    for host in [HostOs::Windows, HostOs::Linux, HostOs::MacOs] {
        assert!(Backend::Native.host_supported(host));
        assert!(Backend::Container.host_supported(host));
        assert_eq!(Backend::Wsl.host_supported(host), host == HostOs::Windows);
        assert_eq!(Backend::Wsm.host_supported(host), host == HostOs::Windows);
        for b in [
            Backend::Wine,
            Backend::Proton,
            Backend::WsmLinux,
            Backend::Lsm,
            Backend::Darling,
        ] {
            assert_eq!(b.host_supported(host), host != HostOs::Windows);
        }
    }

    // Cada fuente tiene gestor nativo y origen lógicos coherentes.
    assert_eq!(SourceId::parse("debian"), Some(SourceId::Apt));
    assert_eq!(SourceId::parse("homebrew"), Some(SourceId::Brew));
    assert_eq!(SourceId::Apt.native_manager(), "apt-get");
    assert_eq!(SourceId::Pacman.native_manager(), "pacman");
    assert_eq!(SourceId::Choco.origin_os().as_str(), "windows");
    assert_eq!(PackageFormat::Cask.brew_kind().map(|k| k.as_str()), Some("cask"));
}

fn sample_state() -> State {
    noop_recipe_deps();
    let wsm_env = EnvironmentRecord {
        id: "wsm:library".into(),
        label: "biblioteca WSM".into(),
        backend: Backend::Wsm,
        root: None,
        container: None,
        wsl_distro: None,
        owned: false,
        host_deps: Vec::new(),
        created_at: 1,
    };
    let darling_env = EnvironmentRecord {
        id: "darling:runtime".into(),
        label: "prefijo Darling".into(),
        backend: Backend::Darling,
        root: None,
        container: None,
        wsl_distro: None,
        owned: false,
        host_deps: Vec::new(),
        created_at: 1,
    };
    let pkg = |key: &str, name: &str, env_id: &str, deps: Vec<String>| PackageRecord {
        key: key.into(),
        source: SourceId::Brew,
        name: name.into(),
        version: "1.0.0".into(),
        format: PackageFormat::Cask,
        backend: if env_id == "wsm:library" {
            Backend::Wsm
        } else {
            Backend::Darling
        },
        env_id: env_id.into(),
        artifact: None,
        dependencies: deps,
        recipe_id: None,
        installed_at: 1,
    };
    let mut packages = std::collections::BTreeMap::new();
    // alpha y beta comparten la biblioteca WSM.
    packages.insert(
        "brew:alpha".into(),
        pkg("brew:alpha", "alpha", "wsm:library", vec![]),
    );
    packages.insert(
        "brew:beta".into(),
        pkg("brew:beta", "beta", "wsm:library", vec![]),
    );
    // gamma vive en Darling y declara depender explícitamente de alpha.
    packages.insert(
        "brew:gamma".into(),
        pkg(
            "brew:gamma",
            "gamma",
            "darling:runtime",
            vec!["brew:alpha".into()],
        ),
    );
    let mut environments = std::collections::BTreeMap::new();
    environments.insert(wsm_env.id.clone(), wsm_env);
    environments.insert(darling_env.id.clone(), darling_env);
    State {
        schema_version: 1,
        packages,
        environments,
        recipes: std::collections::BTreeMap::new(),
    }
}

struct EnvGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    previous: Option<std::ffi::OsString>,
}

impl EnvGuard {
    fn set_state_file(path: &std::path::Path) -> Self {
        let lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let previous = std::env::var_os("WRENCH_STATE_FILE");
        std::env::set_var("WRENCH_STATE_FILE", path);
        Self {
            _lock: lock,
            previous,
        }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(v) => std::env::set_var("WRENCH_STATE_FILE", v),
            None => std::env::remove_var("WRENCH_STATE_FILE"),
        }
    }
}

fn write_fixture(dir: &tempfile::TempDir) -> PathBuf {
    let path = dir.path().join("state.json");
    std::fs::write(&path, serde_json::to_string_pretty(&sample_state()).unwrap()).unwrap();
    path
}

#[test]
fn uninstall_package_only_keeps_environment_and_warns_about_dependents() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_fixture(&dir);
    let _guard = EnvGuard::set_state_file(&path);

    let report = commands::pkg_remove(
        "brew:alpha",
        None,
        false, // no environment flag
        true,  // package-only
        false,
        false, // ejecución real (backend WSM no lanza comandos externos)
        true,  // JSON: sin prompt interactivo
    )
    .expect("desinstalar solo alpha");

    assert_eq!(report.mode, "package");
    assert_eq!(report.removed_packages, vec!["brew:alpha".to_string()]);
    assert_eq!(report.packages.len(), 1);

    let dep_keys: Vec<&str> = report.dependents.iter().map(|d| d.key.as_str()).collect();
    assert!(dep_keys.contains(&"brew:beta"), "dependientes: {dep_keys:?}");
    assert!(dep_keys.contains(&"brew:gamma"), "dependientes: {dep_keys:?}");
    assert!(report
        .dependents
        .iter()
        .any(|d| d.key == "brew:beta" && d.reason == "comparte-entorno"));
    assert!(report
        .dependents
        .iter()
        .any(|d| d.key == "brew:gamma" && d.reason == "dependencia-explicita"));
    assert!(report
        .notes
        .iter()
        .any(|n| n.contains("Siguen registrados") || n.contains("solo 'brew:alpha'")));
    assert!(report
        .notes
        .iter()
        .any(|n| n.contains("Se conserva el entorno 'wsm:library'")));

    let after = state::load_state().unwrap();
    assert!(!after.packages.contains_key("brew:alpha"));
    assert!(after.packages.contains_key("brew:beta"));
    assert!(after.packages.contains_key("brew:gamma"));
    assert!(after.environments.contains_key("wsm:library"));
}

#[test]
fn uninstall_environment_requires_force_for_dependents_and_cleans_everything() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_fixture(&dir);
    let _guard = EnvGuard::set_state_file(&path);

    // Sin --force y sin TTY (json_output=true) debe negarse y no tocar el estado.
    let err = commands::pkg_remove(
        "alpha",
        Some("brew"),
        true,
        false,
        false,
        false,
        true,
    )
    .expect_err("debe exigir --force cuando hay dependientes");
    let msg = err.to_string();
    assert!(msg.contains("--force"), "mensaje inesperado: {msg}");
    assert!(state::load_state().unwrap().packages.contains_key("brew:alpha"));

    // Con --force elimina el entorno compartido y los dependientes explícitos.
    let report = commands::pkg_remove(
        "alpha",
        Some("brew"),
        true,
        false,
        true,
        false,
        true,
    )
    .expect("desinstalar todo con --force");
    assert_eq!(report.mode, "environment");
    let removed = &report.removed_packages;
    for key in ["brew:alpha", "brew:beta", "brew:gamma"] {
        assert!(removed.iter().any(|k| k == key), "falta {key}: {removed:?}");
    }
    assert!(report.cleanup.is_some(), "debe reportar limpieza de entornos");

    let after = state::load_state().unwrap();
    assert!(after.packages.is_empty(), "paquetes restantes: {:?}", after.packages.keys().collect::<Vec<_>>());
    assert!(after.environments.is_empty(), "entornos restantes: {:?}", after.environments.keys().collect::<Vec<_>>());
}

#[test]
fn uninstall_dry_run_reports_plan_without_mutating_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_fixture(&dir);
    let _guard = EnvGuard::set_state_file(&path);

    let report = commands::pkg_remove(
        "brew:alpha",
        None,
        true,
        false,
        true,
        true, // dry-run
        true,
    )
    .expect("plan de desinstalación");
    assert!(report.dry_run);
    assert_eq!(report.mode, "environment");

    let after = state::load_state().unwrap();
    assert_eq!(after.packages.len(), 3);
    assert_eq!(after.environments.len(), 2);
}

#[test]
fn uninstall_recipe_removes_only_directories_it_created() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let created = dir.path().join("nostalgia-ui");
    std::fs::create_dir_all(created.join("src")).unwrap();
    std::fs::write(created.join("src/index.js"), "console.log('ok');").unwrap();

    let mut st = State {
        schema_version: 1,
        ..State::default()
    };
    st.recipes.insert(
        "recipe:nostalgia".into(),
        RecipeRecord {
            id: "nostalgia".into(),
            name: "Nostalgia UI Ecosystem".into(),
            target_dir: dir.path().to_string_lossy().to_string(),
            stack: Some("react".into()),
            created_dirs: vec![created.to_string_lossy().to_string()],
            installed_at: 1,
        },
    );
    std::fs::write(&path, serde_json::to_string_pretty(&st).unwrap()).unwrap();
    let _guard = EnvGuard::set_state_file(&path);

    // dry-run no borra nada
    let plan = commands::remove_recipe("nostalgia", true, true).expect("plan receta");
    assert!(!plan.removed);
    assert!(created.exists());

    let report = commands::remove_recipe("nostalgia", false, true).expect("quitar receta");
    assert!(report.removed);
    assert!(!created.exists(), "el directorio clonado debe eliminarse");
    assert!(dir.path().exists(), "el directorio padre no debe tocarse");
    let after = state::load_state().unwrap();
    assert!(!after.recipes.contains_key("recipe:nostalgia"));
}

#[test]
fn cli_list_and_recipe_plan_json_are_machine_readable() {
    let exe = env!("CARGO_BIN_EXE_wrench");
    let list = Command::new(exe)
        .args(["list", "--json"])
        .env_remove("WRENCH_REGISTRY_DIR")
        .output()
        .expect("ejecutar wrench list");
    assert!(list.status.success(), "stderr: {}", String::from_utf8_lossy(&list.stderr));
    let value: serde_json::Value = serde_json::from_slice(&list.stdout).expect("JSON de list");
    assert_eq!(value.as_array().map(|a| a.len()), Some(5));

    let plan = Command::new(exe)
        .args(["install", "nostalgia", "--stack", "react", "--dry-run", "--json"])
        .env_remove("WRENCH_REGISTRY_DIR")
        .env_remove("WRENCH_STATE_FILE")
        .output()
        .expect("ejecutar wrench install receta");
    assert!(plan.status.success(), "stderr: {}", String::from_utf8_lossy(&plan.stderr));
    let value: serde_json::Value =
        serde_json::from_slice(&plan.stdout).expect("JSON del plan de receta");
    assert_eq!(value["stack"], "react");
    assert!(value["plannedSteps"].is_array());
    assert_eq!(value["missingRequired"].as_array().map(|a| a.len()).is_some(), true);
}
