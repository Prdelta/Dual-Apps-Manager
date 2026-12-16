use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppDef {
    pub id: String,
    pub name: String,
    pub exe: String,
    /// Variables de entorno a fijar al lanzar. Los valores pueden contener `{profile_dir}`.
    pub env: BTreeMap<String, String>,
    /// Argumentos de línea de comandos para el exe. Pueden contener `{profile_dir}`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Ruta (puede contener `{profile_dir}`) cuyo contenido indica sesión iniciada.
    pub login_check: String,
    /// Rutas (pueden empezar por `~`) que se copian al crear un perfil con "copiar config".
    pub copy_from: Vec<String>,
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

pub fn builtin_apps() -> Vec<AppDef> {
    vec![
        AppDef {
            id: "claude".to_string(),
            name: "Claude Code".to_string(),
            exe: "claude".to_string(),
            env: map(&[("CLAUDE_CONFIG_DIR", "{profile_dir}")]),
            args: vec![],
            login_check: "{profile_dir}/.credentials.json".to_string(),
            copy_from: vec!["~/.claude".to_string(), "~/.claude.json".to_string()],
        },
        AppDef {
            id: "codex".to_string(),
            name: "Codex CLI".to_string(),
            exe: "codex".to_string(),
            env: map(&[("CODEX_HOME", "{profile_dir}")]),
            args: vec![],
            login_check: "{profile_dir}/auth.json".to_string(),
            copy_from: vec!["~/.codex".to_string()],
        },
        AppDef {
            id: "opencode".to_string(),
            name: "OpenCode".to_string(),
            exe: "opencode".to_string(),
            env: map(&[
                ("XDG_CONFIG_HOME", "{profile_dir}/config"),
                ("XDG_DATA_HOME", "{profile_dir}/data"),
            ]),
            args: vec![],
            login_check: "{profile_dir}/data/opencode/auth.json".to_string(),
            copy_from: vec![
                "~/.config/opencode".to_string(),
                "~/.local/share/opencode".to_string(),
            ],
        },
    ]
}

/// Fusiona overrides por `id`: reemplaza la app existente o la añade al final.
pub fn apply_overrides(mut base: Vec<AppDef>, overrides: Vec<AppDef>) -> Vec<AppDef> {
    for o in overrides {
        match base.iter_mut().find(|a| a.id == o.id) {
            Some(slot) => *slot = o,
            None => base.push(o),
        }
    }
    base
}

fn substitute(template: &str, profile_dir: &Path) -> String {
    template.replace("{profile_dir}", &profile_dir.to_string_lossy())
}

/// Resuelve las variables de entorno de la app sustituyendo `{profile_dir}`.
pub fn resolve_env(app: &AppDef, profile_dir: &Path) -> BTreeMap<String, String> {
    app.env
        .iter()
        .map(|(k, v)| (k.clone(), substitute(v, profile_dir)))
        .collect()
}

/// Resuelve una ruta plantificada (login_check, copy_from) contra el directorio del perfil.
pub fn resolve_path(template: &str, profile_dir: &Path) -> PathBuf {
    PathBuf::from(substitute(template, profile_dir))
}

/// Resuelve los args de la app sustituyendo `{profile_dir}`.
pub fn resolve_args(app: &AppDef, profile_dir: &Path) -> Vec<String> {
    app.args
        .iter()
        .map(|a| substitute(a, profile_dir))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn find(apps: &[AppDef], id: &str) -> AppDef {
        apps.iter()
            .find(|a| a.id == id)
            .expect("app no encontrada")
            .clone()
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn builtins_tienen_tres_apps() {
        let apps = builtin_apps();
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["claude", "codex", "opencode"]);
    }

    #[test]
    fn claude_env_exacto() {
        let claude = find(&builtin_apps(), "claude");
        assert_eq!(claude.exe, "claude");
        assert_eq!(claude.env, map(&[("CLAUDE_CONFIG_DIR", "{profile_dir}")]));
        assert_eq!(claude.login_check, "{profile_dir}/.credentials.json");
        assert_eq!(claude.copy_from, vec!["~/.claude", "~/.claude.json"]);
    }

    #[test]
    fn codex_env_exacto() {
        let codex = find(&builtin_apps(), "codex");
        assert_eq!(codex.exe, "codex");
        assert_eq!(codex.env, map(&[("CODEX_HOME", "{profile_dir}")]));
        assert_eq!(codex.login_check, "{profile_dir}/auth.json");
        assert_eq!(codex.copy_from, vec!["~/.codex"]);
    }

    #[test]
    fn opencode_env_exacto() {
        let oc = find(&builtin_apps(), "opencode");
        assert_eq!(oc.exe, "opencode");
        assert_eq!(
            oc.env,
            map(&[
                ("XDG_CONFIG_HOME", "{profile_dir}/config"),
                ("XDG_DATA_HOME", "{profile_dir}/data"),
            ])
        );
        assert_eq!(oc.login_check, "{profile_dir}/data/opencode/auth.json");
        assert_eq!(
            oc.copy_from,
            vec!["~/.config/opencode", "~/.local/share/opencode"]
        );
    }

    #[test]
    fn resolve_env_sustituye_placeholder() {
        let claude = find(&builtin_apps(), "claude");
        let dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let env = resolve_env(&claude, &dir);
        assert_eq!(
            env.get("CLAUDE_CONFIG_DIR").map(|s| s.as_str()),
            Some(r"C:\datos\perfiles\claude\trabajo")
        );
    }

    #[test]
    fn builtins_sinan_args() {
        for app in builtin_apps() {
            assert!(app.args.is_empty(), "{} no debería tener args", app.id);
        }
    }

    #[test]
    fn resolve_args_sustituye_placeholder() {
        let mut app = find(&builtin_apps(), "claude");
        app.args = vec!["--user-data-dir".to_string(), "{profile_dir}".to_string()];
        let dir = PathBuf::from(r"C:\datos\perfiles\chrome\trabajo");
        let args = resolve_args(&app, &dir);
        assert_eq!(
            args,
            vec![
                "--user-data-dir".to_string(),
                r"C:\datos\perfiles\chrome\trabajo".to_string()
            ]
        );
    }

    #[test]
    fn override_reemplaza_por_id() {
        let mut override_app = find(&builtin_apps(), "claude");
        override_app.env = map(&[("OTRA", "{profile_dir}")]);
        let merged = apply_overrides(builtin_apps(), vec![override_app]);
        let claude = find(&merged, "claude");
        assert_eq!(claude.env, map(&[("OTRA", "{profile_dir}")]));
        assert_eq!(merged.len(), 3);

        let mut nueva = find(&builtin_apps(), "codex");
        nueva.id = "gemini".to_string();
        let merged = apply_overrides(merged, vec![nueva]);
        assert_eq!(merged.len(), 4);
        assert_eq!(find(&merged, "gemini").id, "gemini");
    }
}
