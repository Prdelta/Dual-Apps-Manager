use crate::registry::AppDef;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegSource {
    Hklm64,
    Hklm32,
    Hkcu,
}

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
    pub source: RegSource,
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

fn read_string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn read_uninstall_key(root: RegKey, path: &str, source: RegSource, out: &mut Vec<InstalledApp>) {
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
            source,
        });
    }
}

/// Enumera las apps instaladas desde el registro (HKLM 64/32-bit + HKCU Uninstall).
pub fn enumerate_installed() -> Vec<InstalledApp> {
    let mut out = Vec::new();
    read_uninstall_key(
        RegKey::predef(HKEY_LOCAL_MACHINE),
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        RegSource::Hklm64,
        &mut out,
    );
    read_uninstall_key(
        RegKey::predef(HKEY_LOCAL_MACHINE),
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        RegSource::Hklm32,
        &mut out,
    );
    read_uninstall_key(
        RegKey::predef(HKEY_CURRENT_USER),
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        RegSource::Hkcu,
        &mut out,
    );
    // Dedupe por (nombre en minúsculas, versión) y orden por nombre.
    let mut seen: HashSet<(String, String)> = HashSet::new();
    out.retain(|a| {
        seen.insert((a.name.to_lowercase(), a.version.clone().unwrap_or_default()))
    });
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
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
            source: RegSource::Hklm64,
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
    fn slugify_basico() {
        assert_eq!(slugify("Claude Code"), "claude-code");
        assert_eq!(slugify("  Mi App 2.0!"), "mi-app-2-0");
        assert_eq!(slugify("://"), "app");
    }

    #[test]
    fn slug_unico() {
        assert_eq!(
            unique_slug("Mi App", &[ "mi-app".to_string() ]),
            "mi-app-2"
        );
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
    fn enumeracion_real_devuelve_apps() {
        let apps = enumerate_installed();
        assert!(
            !apps.is_empty(),
            "la enumeración del registro no devolvió nada"
        );
        assert!(apps.iter().all(|a| !a.name.is_empty()));
    }
}