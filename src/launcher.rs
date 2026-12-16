use crate::registry::{resolve_env, AppDef};
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    /// Entorno a añadir al spawn directo (fallback sin Windows Terminal).
    /// Vacío en la ruta wt.exe (ahí el entorno viaja en el cmdline de cmd).
    pub env: BTreeMap<String, String>,
}

fn quote(path: &Path) -> String {
    format!("\"{}\"", path.to_string_lossy())
}

/// `set "K=V" && ...` en orden alfabético (BTreeMap). Termina en "&& ".
pub fn env_prefix(envs: &BTreeMap<String, String>) -> String {
    let mut s = String::new();
    for (k, v) in envs {
        s.push_str(&format!("set \"{}={}\" && ", k, v));
    }
    s
}

fn cmdline(app: &AppDef, exe: &Path, profile_dir: &Path) -> String {
    format!(
        "{}{}",
        env_prefix(&resolve_env(app, profile_dir)),
        quote(exe)
    )
}

/// Construye el plan de lanzamiento. Con `wt_available` usa Windows Terminal;
/// sin él, spawn directo del exe con el entorno del perfil (consola nueva).
pub fn build_plan(
    app: &AppDef,
    exe: &Path,
    profile_dir: &Path,
    workdir: &Path,
    wt_available: bool,
) -> LaunchPlan {
    let envs = resolve_env(app, profile_dir);
    if wt_available {
        let profile_name = profile_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "perfil".to_string());
        return LaunchPlan {
            program: "wt.exe".to_string(),
            args: vec![
                "-d".to_string(),
                quote(workdir),
                "new-tab".to_string(),
                "--title".to_string(),
                format!("{} · {}", app.name, profile_name),
                "cmd".to_string(),
                "/k".to_string(),
                cmdline(app, exe, profile_dir),
            ],
            env: BTreeMap::new(),
        };
    }
    let ext = exe
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == "cmd" || ext == "bat" {
        // Los wrappers batch necesitan cmd /c con citación simple.
        LaunchPlan {
            program: "cmd.exe".to_string(),
            args: vec!["/c".to_string(), quote(exe)],
            env: envs,
        }
    } else {
        LaunchPlan {
            program: exe.to_string_lossy().to_string(),
            args: vec![],
            env: envs,
        }
    }
}

/// Crea la carpeta del perfil (CODEX_HOME debe existir) y lanza el plan.
/// Con `DUALES_DRY_RUN=1` no spawnea (solo crea la carpeta).
pub fn launch(plan: &LaunchPlan, profile_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(profile_dir)
        .with_context(|| format!("no se pudo crear {}", profile_dir.display()))?;
    if std::env::var("DUALES_DRY_RUN").is_ok() {
        return Ok(());
    }
    let mut cmd = std::process::Command::new(&plan.program);
    cmd.args(&plan.args).envs(&plan.env);
    #[cfg(windows)]
    if !plan.env.is_empty() {
        // Consola nueva para el spawn directo (el wt.exe ya es GUI).
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x00000010;
        cmd.creation_flags(CREATE_NEW_CONSOLE);
    }
    cmd.spawn()
        .with_context(|| format!("no se pudo lanzar {}", plan.program))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::builtin_apps;
    use std::path::PathBuf;

    fn claude() -> crate::registry::AppDef {
        builtin_apps()
            .into_iter()
            .find(|a| a.id == "claude")
            .unwrap()
    }

    #[test]
    fn env_prefix_ordena_y_cita() {
        let mut envs = std::collections::BTreeMap::new();
        envs.insert("B".to_string(), "2".to_string());
        envs.insert("A".to_string(), "1".to_string());
        assert_eq!(env_prefix(&envs), "set \"A=1\" && set \"B=2\" && ");
    }

    #[test]
    fn plan_con_wt() {
        let app = claude();
        let exe = PathBuf::from(r"C:\tools\claude.exe");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, true);
        assert_eq!(plan.program, "wt.exe");
        assert!(plan.args.contains(&"-d".to_string()));
        assert!(plan.args.contains(&"\"C:\\proyectos\\demo\"".to_string()));
        assert!(plan.args.contains(&"new-tab".to_string()));
        let tpos = plan
            .args
            .iter()
            .position(|a| a == "--title")
            .expect("--title");
        assert!(plan.args[tpos + 1].contains("Claude Code"));
        assert!(plan.args[tpos + 1].contains("trabajo"));
        let kpos = plan.args.iter().position(|a| a == "/k").expect("/k");
        let cmdline = &plan.args[kpos + 1];
        assert!(
            cmdline.contains("set \"CLAUDE_CONFIG_DIR=C:\\datos\\perfiles\\claude\\trabajo\""),
            "cmdline: {}",
            cmdline
        );
        assert!(cmdline.contains("\"C:\\tools\\claude.exe\""));
        assert!(cmdline.starts_with("set "), "el cmdline debe empezar por set (citación cmd)");
    }

    #[test]
    fn plan_sin_wt_lanza_exe_directo_con_env() {
        let app = claude();
        let exe = PathBuf::from(r"C:\tools\claude.exe");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, false);
        assert_eq!(plan.program, r"C:\tools\claude.exe");
        assert!(plan.args.is_empty());
        assert_eq!(
            plan.env.get("CLAUDE_CONFIG_DIR").map(|s| s.as_str()),
            Some(r"C:\datos\perfiles\claude\trabajo")
        );
    }

    #[test]
    fn plan_cmd_envuelve_batch() {
        let app = claude();
        let exe = PathBuf::from(r"C:\Users\x\AppData\Roaming\npm\claude.cmd");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, false);
        assert_eq!(plan.program, "cmd.exe");
        assert_eq!(
            plan.args,
            vec!["/c".to_string(), "\"C:\\Users\\x\\AppData\\Roaming\\npm\\claude.cmd\"".to_string()]
        );
        assert!(plan.env.contains_key("CLAUDE_CONFIG_DIR"));
    }

    #[test]
    fn plan_cita_rutas_con_espacios() {
        let app = claude();
        let exe = PathBuf::from(r"C:\mi tools\claude.exe");
        let profile_dir = PathBuf::from(r"C:\mi datos\claude trabajo");
        let workdir = PathBuf::from(r"C:\mi proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, true);
        let kpos = plan.args.iter().position(|a| a == "/k").expect("/k");
        let cmdline = &plan.args[kpos + 1];
        assert!(
            cmdline.contains("set \"CLAUDE_CONFIG_DIR=C:\\mi datos\\claude trabajo\""),
            "cmdline: {}",
            cmdline
        );
        assert!(cmdline.contains("\"C:\\mi tools\\claude.exe\""));
    }

    #[test]
    fn launch_crea_carpeta_en_dry_run() {
        let tmp = tempfile::tempdir().unwrap();
        let profile_dir = tmp.path().join("perfiles").join("claude").join("trabajo");
        let app = claude();
        let exe = PathBuf::from(r"C:\tools\claude.exe");
        let workdir = tmp.path().to_path_buf();
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, true);
        unsafe { std::env::set_var("DUALES_DRY_RUN", "1") };
        let result = launch(&plan, &profile_dir);
        unsafe { std::env::remove_var("DUALES_DRY_RUN") };
        result.unwrap();
        assert!(profile_dir.is_dir());
    }
}