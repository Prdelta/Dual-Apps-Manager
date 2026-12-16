use std::path::PathBuf;

/// Extensiones candidatas, en orden de prioridad.
const EXTENSIONS: [&str; 4] = ["", ".exe", ".cmd", ".bat"];

/// Busca `name` (con las extensiones candidatas) dentro de `dirs`.
pub fn find_exe_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        for ext in EXTENSIONS {
            let candidate = dir.join(format!("{}{}", name, ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Busca el ejecutable en el PATH del sistema y en `%APPDATA%\npm` (instalaciones npm globales).
pub fn find_exe(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(path_var) = std::env::var("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    find_exe_in(name, &dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_cmd_en_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("claude.cmd"), "").unwrap();
        assert_eq!(
            find_exe_in("claude", &[tmp.path().to_path_buf()]),
            Some(tmp.path().join("claude.cmd"))
        );
    }

    #[test]
    fn prioriza_extensiones() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("fake.exe"), "").unwrap();
        std::fs::write(tmp.path().join("fake.cmd"), "").unwrap();
        assert_eq!(
            find_exe_in("fake", &[tmp.path().to_path_buf()]),
            Some(tmp.path().join("fake.exe"))
        );
    }

    #[test]
    fn encuentra_sin_extension() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("plain"), "").unwrap();
        assert_eq!(
            find_exe_in("plain", &[tmp.path().to_path_buf()]),
            Some(tmp.path().join("plain"))
        );
    }

    #[test]
    fn no_encuentra_inexistente() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            find_exe_in("nope", &[tmp.path().to_path_buf()]),
            None
        );
    }
}