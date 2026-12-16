use crate::registry::AppDef;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// Rechaza nombres vacíos, ".", ".." y los que contienen separadores de ruta o dos puntos.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." {
        bail!("nombre de perfil inválido: {:?}", name);
    }
    if name.contains('/') || name.contains('\\') || name.contains(':') {
        bail!("nombre de perfil inválido: {:?}", name);
    }
    Ok(())
}

fn resolve(perfiles_root: &Path, app: &str, name: &str) -> Result<PathBuf> {
    validate_name(app)?;
    validate_name(name)?;
    Ok(perfiles_root.join(app).join(name))
}

/// Verifica (vía canonicalize) que `target` está dentro de `perfiles_root`.
fn ensure_inside(perfiles_root: &Path, target: &Path) -> Result<PathBuf> {
    let root = std::fs::canonicalize(perfiles_root)
        .with_context(|| format!("no se pudo resolver {}", perfiles_root.display()))?;
    let canon = std::fs::canonicalize(target)
        .with_context(|| format!("no se pudo resolver {}", target.display()))?;
    if !canon.starts_with(&root) {
        bail!("ruta fuera de perfiles: {}", canon.display());
    }
    Ok(canon)
}

/// Crea la carpeta del perfil `<perfiles_root>/<app>/<name>`.
pub fn create(perfiles_root: &Path, app: &str, name: &str) -> Result<PathBuf> {
    let dir = resolve(perfiles_root, app, name)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("no se pudo crear {}", dir.display()))?;
    ensure_inside(perfiles_root, &dir)?;
    Ok(dir)
}

/// Renombra la carpeta de un perfil y devuelve la nueva ruta.
pub fn rename(perfiles_root: &Path, app: &str, old: &str, new: &str) -> Result<PathBuf> {
    let src = resolve(perfiles_root, app, old)?;
    let dst = resolve(perfiles_root, app, new)?;
    ensure_inside(perfiles_root, &src)?;
    std::fs::rename(&src, &dst)
        .with_context(|| format!("no se pudo renombrar {}", src.display()))?;
    Ok(dst)
}

/// Borra la carpeta del perfil, solo si está dentro de `perfiles_root`.
pub fn delete(perfiles_root: &Path, app: &str, name: &str) -> Result<()> {
    let dir = resolve(perfiles_root, app, name)?;
    let canon = ensure_inside(perfiles_root, &dir)?;
    std::fs::remove_dir_all(&canon)
        .with_context(|| format!("no se pudo borrar {}", canon.display()))?;
    Ok(())
}

/// true si el archivo de login existe y no está vacío.
pub fn is_logged_in(login_check_path: &Path) -> bool {
    std::fs::metadata(login_check_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

fn expand_tilde(path: &str) -> PathBuf {
    match (path.strip_prefix('~'), std::env::var("USERPROFILE")) {
        (Some(rest), Ok(home)) => PathBuf::from(home).join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(path),
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)
            .with_context(|| format!("no se pudo crear {}", dst.display()))?;
        for entry in
            std::fs::read_dir(src).with_context(|| format!("no se pudo leer {}", src.display()))?
        {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst).with_context(|| format!("no se pudo copiar {}", src.display()))?;
    }
    Ok(())
}

/// Copia (nunca mueve) las rutas de `app.copy_from` dentro de `profile_dir`.
/// Devuelve las fuentes que existieron y se copiaron; las inexistentes se omiten.
pub fn copy_existing_config(app: &AppDef, profile_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut copied = Vec::new();
    for source in &app.copy_from {
        let src = expand_tilde(source);
        if !src.exists() {
            continue;
        }
        let file_name = src
            .file_name()
            .with_context(|| format!("ruta sin nombre: {}", src.display()))?;
        copy_recursive(&src, &profile_dir.join(file_name))?;
        copied.push(src);
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::AppDef;
    use std::collections::BTreeMap;

    #[test]
    fn rechaza_nombres_peligrosos() {
        for bad in ["", "..", ".", "a/b", "a\\b", "a:b"] {
            assert!(validate_name(bad).is_err(), "debería rechazar {:?}", bad);
        }
        assert!(validate_name("trabajo").is_ok());
        assert!(validate_name("mi perfil 2").is_ok());
    }

    #[test]
    fn create_crea_directorio() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("perfiles");
        let dir = create(&root, "claude", "trabajo").unwrap();
        assert!(dir.is_dir());
        assert_eq!(dir, root.join("claude").join("trabajo"));
    }

    #[test]
    fn delete_solo_dentro_de_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("perfiles");
        create(&root, "claude", "trabajo").unwrap();
        delete(&root, "claude", "trabajo").unwrap();
        assert!(!root.join("claude").join("trabajo").exists());
        // traversal: borrar ".." debe fallar sin tocar nada
        assert!(delete(&root, "claude", "..").is_err());
        assert!(root.exists());
    }

    #[test]
    fn rename_mueve_directorio() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("perfiles");
        create(&root, "claude", "viejo").unwrap();
        let dst = rename(&root, "claude", "viejo", "nuevo").unwrap();
        assert!(dst.is_dir());
        assert!(!root.join("claude").join("viejo").exists());
    }

    #[test]
    fn is_logged_in_detecta_vacio() {
        let tmp = tempfile::tempdir().unwrap();
        let check = tmp.path().join("creds.json");
        assert!(!is_logged_in(&check));
        std::fs::write(&check, "").unwrap();
        assert!(!is_logged_in(&check));
        std::fs::write(&check, "{}").unwrap();
        assert!(is_logged_in(&check));
    }

    #[test]
    fn copy_existing_config_copia_y_omite() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source.txt");
        std::fs::write(&source, "contenido").unwrap();
        let missing = tmp.path().join("missing.txt");
        let app = AppDef {
            id: "fake".to_string(),
            name: "Fake".to_string(),
            exe: "fake".to_string(),
            env: BTreeMap::new(),
            args: vec![],
            login_check: String::new(),
            copy_from: vec![
                source.to_string_lossy().to_string(),
                missing.to_string_lossy().to_string(),
            ],
        };
        let profile_dir = tmp.path().join("perfil");
        std::fs::create_dir_all(&profile_dir).unwrap();
        let copied = copy_existing_config(&app, &profile_dir).unwrap();
        assert_eq!(copied, vec![source]);
        assert_eq!(
            std::fs::read(profile_dir.join("source.txt")).unwrap(),
            b"contenido"
        );
    }
}
