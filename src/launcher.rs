use crate::registry::{AppDef, resolve_args, resolve_env};
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    /// Entorno a añadir al spawn directo (fallback sin Windows Terminal).
    /// Vacío en la ruta wt.exe (ahí el entorno viaja en el cmdline de cmd).
    pub env: BTreeMap<String, String>,
    /// Directorio de trabajo del proceso lanzado (el elegido por el usuario).
    pub workdir: PathBuf,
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
    // El cmdline nunca debe empezar con comilla (cmd /k se la come): sin env,
    // prefix con un `set` inocuo.
    let envs = resolve_env(app, profile_dir);
    let mut s = if envs.is_empty() {
        "set \"DUALES_LAUNCH=1\" && ".to_string()
    } else {
        env_prefix(&envs)
    };
    s.push_str(&quote(exe));
    for arg in resolve_args(app, profile_dir) {
        s.push(' ');
        s.push_str(&format!("\"{}\"", arg));
    }
    s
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
            workdir: workdir.to_path_buf(),
        };
    }
    // Fallback sin Windows Terminal: spawn directo (exe o wrapper .cmd/.bat —
    // CreateProcess los ejecuta directamente, verificado por probe con rutas
    // que contienen espacios) con el entorno del perfil y consola nueva.
    LaunchPlan {
        program: exe.to_string_lossy().to_string(),
        args: resolve_args(app, profile_dir),
        env: envs,
        workdir: workdir.to_path_buf(),
    }
}

/// Crea la carpeta del perfil (CODEX_HOME debe existir) y lanza el plan.
/// Con `DUALES_DRY_RUN=1` no spawnea (solo crea la carpeta).
pub fn launch(plan: &LaunchPlan, profile_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(profile_dir)
        .with_context(|| format!("no se pudo crear {}", profile_dir.display()))?;
    if !plan.workdir.exists() {
        bail!(
            "el directorio de trabajo no existe: {}",
            plan.workdir.display()
        );
    }
    if std::env::var("DUALES_DRY_RUN").is_ok() {
        return Ok(());
    }
    let mut cmd = std::process::Command::new(&plan.program);
    cmd.args(&plan.args)
        .envs(&plan.env)
        .current_dir(&plan.workdir);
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

    /// App tipo navegador Chromium: sin env, con args --user-data-dir.
    fn chrome_app() -> crate::registry::AppDef {
        crate::registry::AppDef {
            id: "chrome".to_string(),
            name: "Google Chrome".to_string(),
            exe: "chrome".to_string(),
            env: std::collections::BTreeMap::new(),
            args: vec!["--user-data-dir".to_string(), "{profile_dir}".to_string()],
            login_check: String::new(),
            copy_from: vec![],
        }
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
        assert!(
            cmdline.starts_with("set "),
            "el cmdline debe empezar por set (citación cmd)"
        );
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
    fn plan_cmd_spawn_directo() {
        let app = claude();
        let exe = PathBuf::from(r"C:\Users\x\AppData\Roaming\npm\claude.cmd");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, false);
        // CreateProcess ejecuta .cmd/.bat directamente (verificado por probe con
        // rutas que contienen espacios): no hace falta envolver en cmd /c.
        assert_eq!(plan.program, r"C:\Users\x\AppData\Roaming\npm\claude.cmd");
        assert!(plan.args.is_empty());
        assert!(plan.env.contains_key("CLAUDE_CONFIG_DIR"));
        assert_eq!(plan.workdir, workdir);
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

    /// Serializa los tests que tocan DUALES_DRY_RUN (env vars son globales).
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn cmdline_sin_env_prefijo_set() {
        let app = chrome_app();
        let exe = PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\chrome\trabajo");
        let plan = build_plan(&app, &exe, &profile_dir, &profile_dir, true);
        let kpos = plan.args.iter().position(|a| a == "/k").expect("/k");
        let cmdline = &plan.args[kpos + 1];
        assert!(
            cmdline.starts_with("set \"DUALES_LAUNCH=1\" && "),
            "cmdline: {}",
            cmdline
        );
        assert!(
            cmdline.contains("\"--user-data-dir\""),
            "cmdline: {}",
            cmdline
        );
        assert!(
            cmdline.contains("\"C:\\datos\\perfiles\\chrome\\trabajo\""),
            "cmdline: {}",
            cmdline
        );
    }

    #[test]
    fn plan_fallback_lleva_args_resueltos() {
        let app = chrome_app();
        let exe = PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\chrome\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, false);
        assert_eq!(
            plan.program,
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        );
        assert_eq!(
            plan.args,
            vec![
                "--user-data-dir".to_string(),
                r"C:\datos\perfiles\chrome\trabajo".to_string()
            ]
        );
    }

    #[test]
    fn launch_crea_carpeta_en_dry_run() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn plan_lleva_workdir() {
        let app = claude();
        let exe = PathBuf::from(r"C:\tools\claude.exe");
        let profile_dir = PathBuf::from(r"C:\datos\perfiles\claude\trabajo");
        let workdir = PathBuf::from(r"C:\proyectos\demo");
        let plan_wt = build_plan(&app, &exe, &profile_dir, &workdir, true);
        assert_eq!(plan_wt.workdir, workdir);
        let plan_directo = build_plan(&app, &exe, &profile_dir, &workdir, false);
        assert_eq!(plan_directo.workdir, workdir);
        let plan_batch = build_plan(
            &app,
            &PathBuf::from(r"C:\npm\claude.cmd"),
            &profile_dir,
            &workdir,
            false,
        );
        assert_eq!(plan_batch.workdir, workdir);
    }

    #[test]
    fn launch_rechaza_workdir_inexistente() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let profile_dir = tmp.path().join("perfil");
        let workdir = tmp.path().join("no-existe");
        let app = claude();
        let exe = PathBuf::from(r"C:\tools\claude.exe");
        let plan = build_plan(&app, &exe, &profile_dir, &workdir, true);
        let err = launch(&plan, &profile_dir).unwrap_err();
        assert!(err.to_string().contains("no existe"), "{:#}", err);
    }

    /// Test de integración real: spawnea un batch fake vía el plan de fallback
    /// y verifica que el entorno del perfil y el workdir llegan al proceso.
    #[test]
    fn launch_real_propaga_env_y_workdir() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let profile_dir = tmp.path().join("perfil");
        let workdir = tmp.path().join("trabajo");
        std::fs::create_dir_all(&workdir).unwrap();
        let script = tmp.path().join("fake.cmd");
        std::fs::write(
            &script,
            "@echo off\r\n>out.txt echo %CLAUDE_CONFIG_DIR%\r\n",
        )
        .unwrap();
        let app = claude();
        let plan = build_plan(&app, &script, &profile_dir, &workdir, false);
        unsafe { std::env::remove_var("DUALES_DRY_RUN") };
        launch(&plan, &profile_dir).unwrap();
        let out = workdir.join("out.txt");
        let mut content = String::new();
        for _ in 0..50 {
            if out.exists() {
                content = std::fs::read_to_string(&out).unwrap_or_default();
                if !content.trim().is_empty() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            content.contains(&profile_dir.to_string_lossy().to_string()),
            "out.txt no recibió el entorno del perfil: {:?}",
            content
        );
    }
}
