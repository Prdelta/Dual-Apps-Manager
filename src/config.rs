use crate::registry::AppDef;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub app: String,
    pub name: String,
    #[serde(default)]
    pub last_workdir: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// Carpeta de datos; se resuelve en runtime, no se serializa.
    #[serde(skip)]
    pub data_dir: PathBuf,
    #[serde(rename = "apps", default)]
    pub app_overrides: Vec<AppDef>,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

/// Resuelve la carpeta de datos: valor de entorno si no vacío, si no `datos`.
pub fn data_dir_from(env_value: Option<&str>) -> PathBuf {
    match env_value {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from("datos"),
    }
}

pub fn data_dir() -> PathBuf {
    data_dir_from(std::env::var("DUALES_DATA_DIR").ok().as_deref())
}

/// Ruta de la carpeta de un perfil: `<data_dir>/perfiles/<app>/<name>`.
pub fn profile_dir(data_dir: &Path, app: &str, name: &str) -> PathBuf {
    data_dir.join("perfiles").join(app).join(name)
}

/// Carga la config. Si el archivo no existe, devuelve la config default con
/// `data_dir` = directorio padre de la ruta. Si el TOML es inválido, error con el nombre del archivo.
pub fn load(path: &Path) -> Result<Config> {
    let data_dir = path
        .parent()
        .context("la ruta de config no tiene directorio padre")?
        .to_path_buf();
    if !path.exists() {
        return Ok(Config {
            data_dir,
            app_overrides: vec![],
            profiles: vec![],
        });
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("no se pudo leer {}", path.display()))?;
    let mut cfg: Config =
        toml::from_str(&text).with_context(|| format!("config corrupto en {}", path.display()))?;
    cfg.data_dir = data_dir;
    Ok(cfg)
}

/// Guarda la config como TOML, creando el directorio padre si hace falta.
pub fn save(cfg: &Config, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("no se pudo crear {}", parent.display()))?;
    }
    let text = toml::to_string(cfg).context("no se pudo serializar la config")?;
    std::fs::write(path, text)
        .with_context(|| format!("no se pudo escribir {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample_config(dir: &Path) -> Config {
        Config {
            data_dir: dir.to_path_buf(),
            app_overrides: vec![AppDef {
                id: "claude".to_string(),
                name: "Claude Code".to_string(),
                exe: "claude".to_string(),
                env: BTreeMap::new(),
                args: vec![],
                login_check: String::new(),
                copy_from: vec![],
            }],
            profiles: vec![
                Profile {
                    app: "claude".to_string(),
                    name: "trabajo".to_string(),
                    last_workdir: Some(PathBuf::from("D:/proyectos/x")),
                },
                Profile {
                    app: "codex".to_string(),
                    name: "personal".to_string(),
                    last_workdir: None,
                },
            ],
        }
    }

    #[test]
    fn load_inexistente_devuelve_default() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        let cfg = load(&path).unwrap();
        assert_eq!(cfg.data_dir, tmp.path());
        assert!(cfg.profiles.is_empty());
        assert!(cfg.app_overrides.is_empty());
    }

    #[test]
    fn load_corrupto_devuelve_error() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        std::fs::write(&path, "[invalid").unwrap();
        let err = load(&path).unwrap_err();
        assert!(err.to_string().contains("config.toml"));
    }

    #[test]
    fn roundtrip_save_load() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        let cfg = sample_config(tmp.path());
        save(&cfg, &path).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.profiles, cfg.profiles);
        assert_eq!(loaded.app_overrides, cfg.app_overrides);
        assert_eq!(loaded.data_dir, cfg.data_dir);
    }

    #[test]
    fn profile_dir_une_rutas() {
        assert_eq!(
            profile_dir(Path::new("D:/datos"), "claude", "trabajo"),
            PathBuf::from("D:/datos/perfiles/claude/trabajo")
        );
    }

    #[test]
    fn data_dir_respeta_env() {
        assert_eq!(
            data_dir_from(Some("C:/otro/datos")),
            PathBuf::from("C:/otro/datos")
        );
        assert_eq!(data_dir_from(None), PathBuf::from("datos"));
        assert_eq!(data_dir_from(Some("")), PathBuf::from("datos"));
    }
}
