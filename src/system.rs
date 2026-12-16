use crate::registry::AppDef;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Coincide con una AppDef conocida (CLI con config aislable).
    Aislado,
    /// Navegador Chromium: se duplica con --user-data-dir.
    PerfilesNativos,
    /// Redirigiendo APPDATA/LOCALAPPDATA/TEMP al perfil.
    BestEffort,
    /// Sin ejecutable localizable: no duplicable.
    SinEjecutable,
}

#[derive(Clone, Debug)]
pub struct InstalledApp {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub exe: Option<PathBuf>,
}

/// Stems de ejecutables Chromium que aceptan --user-data-dir.
const CHROMIUM_STEMS: [&str; 6] = ["chrome", "msedge", "brave", "opera", "vivaldi", "chromium"];

/// Parsea un `DisplayIcon` de registro (`<ruta>,<indice>` o `<ruta>`) a ruta de exe.
pub fn parse_display_icon(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let path = match raw.rsplit_once(',') {
        Some((p, idx)) if !idx.is_empty() && idx.chars().all(|c| c.is_ascii_digit()) => p.trim(),
        _ => raw,
    };
    // Muchos instaladores envuelven DisplayIcon en comillas; las rutas de
    // Windows no pueden contener `"` así que quitarlas es seguro.
    let path = path.trim_matches('"');
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

/// No-alfa → '-', minúsculas, sin guiones repetidos/finales; vacío → "app".
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            last_dash = false;
        } else if !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "app".to_string()
    } else {
        out
    }
}

/// Slug único frente a `taken`, sufijando -2, -3, ...
pub fn unique_slug(name: &str, taken: &[String]) -> String {
    let base = slugify(name);
    if !taken.contains(&base) {
        return base;
    }
    let mut i = 2;
    loop {
        let candidate = format!("{base}-{i}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// Categoría de duplicabilidad de una app instalada.
pub fn categorize(app: &InstalledApp, known: &[AppDef]) -> Category {
    let Some(exe) = &app.exe else {
        return Category::SinEjecutable;
    };
    if !exe.is_absolute() {
        return Category::SinEjecutable;
    }
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let known_match = known.iter().any(|k| {
        Path::new(&k.exe)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
            == stem
    });
    if known_match {
        return Category::Aislado;
    }
    if CHROMIUM_STEMS.contains(&stem.as_str()) {
        return Category::PerfilesNativos;
    }
    Category::BestEffort
}

fn best_effort_env() -> BTreeMap<String, String> {
    [
        ("APPDATA", "{profile_dir}/AppData/Roaming"),
        ("LOCALAPPDATA", "{profile_dir}/AppData/Local"),
        ("TEMP", "{profile_dir}/Temp"),
        ("TMP", "{profile_dir}/Temp"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Genera una AppDef dinámica para una app del sistema:
/// Chromium → args `--user-data-dir` (perfil nativo); el resto → env best-effort.
pub fn app_def_for_installed(app: &InstalledApp, taken: &[String]) -> AppDef {
    let id = unique_slug(&app.name, taken);
    let exe = app
        .exe
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let chromium = categorize(app, &[]) == Category::PerfilesNativos;
    AppDef {
        id,
        name: app.name.clone(),
        exe,
        env: if chromium {
            BTreeMap::new()
        } else {
            best_effort_env()
        },
        args: if chromium {
            vec![
                "--user-data-dir".to_string(),
                "{profile_dir}".to_string(),
                "--no-first-run".to_string(),
                "--no-default-browser-check".to_string(),
            ]
        } else {
            vec![]
        },
        login_check: String::new(),
        copy_from: vec![],
    }
}

fn read_string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn read_uninstall_key(root: RegKey, path: &str, out: &mut Vec<InstalledApp>) {
    let Ok(key) = root.open_subkey_with_flags(path, KEY_READ) else {
        return;
    };
    for name in key.enum_keys().flatten() {
        let Ok(sub) = key.open_subkey(&name) else {
            continue;
        };
        let Some(display_name) = read_string(&sub, "DisplayName") else {
            continue;
        };
        if sub.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
            continue;
        }
        let exe = read_string(&sub, "DisplayIcon")
            .and_then(|raw| parse_display_icon(&raw))
            .filter(|p| p.is_absolute());
        out.push(InstalledApp {
            name: display_name,
            version: read_string(&sub, "DisplayVersion"),
            publisher: read_string(&sub, "Publisher"),
            exe,
        });
    }
}

/// Enumera las apps instaladas desde el registro (HKLM 64/32-bit + HKCU Uninstall).
pub fn enumerate_installed() -> Vec<InstalledApp> {
    let mut out = Vec::new();
    read_uninstall_key(
        RegKey::predef(HKEY_LOCAL_MACHINE),
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        &mut out,
    );
    read_uninstall_key(
        RegKey::predef(HKEY_LOCAL_MACHINE),
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        &mut out,
    );
    read_uninstall_key(
        RegKey::predef(HKEY_CURRENT_USER),
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        &mut out,
    );
    // Dedupe por (nombre en minúsculas, versión) y orden por nombre.
    let mut seen: HashSet<(String, String)> = HashSet::new();
    out.retain(|a| seen.insert((a.name.to_lowercase(), a.version.clone().unwrap_or_default())));
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::builtin_apps;

    fn app(name: &str, exe: Option<&str>) -> InstalledApp {
        InstalledApp {
            name: name.to_string(),
            version: None,
            publisher: None,
            exe: exe.map(PathBuf::from),
        }
    }

    #[test]
    fn parse_display_icon_ruta_con_indice() {
        assert_eq!(
            parse_display_icon(r"C:\Program Files\App\app.exe,0"),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
    }

    #[test]
    fn parse_display_icon_solo_ruta() {
        assert_eq!(
            parse_display_icon(r"C:\Tools\claude.cmd"),
            Some(PathBuf::from(r"C:\Tools\claude.cmd"))
        );
    }

    #[test]
    fn parse_display_icon_ruta_con_coma() {
        assert_eq!(
            parse_display_icon(r"C:\Apps\Mi, App\app.exe,0"),
            Some(PathBuf::from(r"C:\Apps\Mi, App\app.exe"))
        );
    }

    #[test]
    fn parse_display_icon_vacio() {
        assert_eq!(parse_display_icon(""), None);
    }

    #[test]
    fn parse_display_icon_ruta_entre_comillas() {
        // Muchos instaladores envuelven DisplayIcon en comillas.
        assert_eq!(
            parse_display_icon(r#""C:\Program Files\App\app.exe",0"#),
            Some(PathBuf::from(r"C:\Program Files\App\app.exe"))
        );
        assert_eq!(
            parse_display_icon(r#""C:\Tools\claude.exe""#),
            Some(PathBuf::from(r"C:\Tools\claude.exe"))
        );
    }

    #[test]
    fn slugify_basico() {
        assert_eq!(slugify("Claude Code"), "claude-code");
        assert_eq!(slugify("  Mi App 2.0!"), "mi-app-2-0");
        assert_eq!(slugify("://"), "app");
    }

    #[test]
    fn slug_unico() {
        assert_eq!(unique_slug("Mi App", &["mi-app".to_string()]), "mi-app-2");
        assert_eq!(unique_slug("Otra App", &["mi-app".to_string()]), "otra-app");
    }

    #[test]
    fn categorize_navegadores_chromium() {
        let chrome = app(
            "Google Chrome",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        );
        assert_eq!(categorize(&chrome, &[]), Category::PerfilesNativos);
        let edge = app(
            "Microsoft Edge",
            Some(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        );
        assert_eq!(categorize(&edge, &[]), Category::PerfilesNativos);
    }

    #[test]
    fn categorize_conocida_aislada() {
        let known = builtin_apps();
        let claude_app = app("Claude Code", Some(r"C:\npm\claude.exe"));
        assert_eq!(categorize(&claude_app, &known), Category::Aislado);
    }

    #[test]
    fn categorize_sin_ejecutable() {
        let sin = app("App Sin Exe", None);
        assert_eq!(categorize(&sin, &[]), Category::SinEjecutable);
        let dll = app("Icono DLL", Some("shell32.dll"));
        assert_eq!(categorize(&dll, &[]), Category::SinEjecutable);
    }

    #[test]
    fn categorize_best_effort_por_defecto() {
        let discord = app(
            "Discord",
            Some(r"C:\Users\x\AppData\Local\Discord\Update.exe"),
        );
        assert_eq!(categorize(&discord, &[]), Category::BestEffort);
    }

    #[test]
    fn app_def_chromium_lleva_args() {
        let chrome = app(
            "Google Chrome",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        );
        let def = app_def_for_installed(&chrome, &[]);
        assert_eq!(def.id, "google-chrome");
        assert!(def.env.is_empty());
        assert_eq!(def.args[0], "--user-data-dir");
        assert_eq!(def.args[1], "{profile_dir}");
        assert!(def.login_check.is_empty());
        assert!(def.copy_from.is_empty());
    }

    #[test]
    fn app_def_best_effort_lleva_env() {
        let discord = app(
            "Discord",
            Some(r"C:\Users\x\AppData\Local\Discord\Discord.exe"),
        );
        let def = app_def_for_installed(&discord, &[]);
        assert!(def.args.is_empty());
        assert_eq!(
            def.env.get("APPDATA").map(|s| s.as_str()),
            Some("{profile_dir}/AppData/Roaming")
        );
        assert_eq!(
            def.env.get("LOCALAPPDATA").map(|s| s.as_str()),
            Some("{profile_dir}/AppData/Local")
        );
        assert_eq!(
            def.env.get("TEMP").map(|s| s.as_str()),
            Some("{profile_dir}/Temp")
        );
        assert_eq!(
            def.env.get("TMP").map(|s| s.as_str()),
            Some("{profile_dir}/Temp")
        );
    }

    #[test]
    fn app_def_ids_unicos() {
        let a = app("Mi App", Some(r"C:\a\mi app.exe"));
        let b = app("Mi App", Some(r"C:\b\mi app.exe"));
        let def_a = app_def_for_installed(&a, &[]);
        let def_b = app_def_for_installed(&b, &[def_a.id.clone()]);
        assert_eq!(def_a.id, "mi-app");
        assert_eq!(def_b.id, "mi-app-2");
    }

    #[test]
    fn enumeracion_real_devuelve_apps() {
        let apps = enumerate_installed();
        assert!(
            !apps.is_empty(),
            "la enumeración del registro no devolvió nada"
        );
        assert!(apps.iter().all(|a| !a.name.is_empty()));
    }
}
