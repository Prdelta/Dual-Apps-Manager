# Dual Apps Manager — Plan de Implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Gestor de escritorio en Rust (egui) para Windows que lanza Claude Code, Codex CLI y OpenCode con perfiles aislados, cada uno con su propia cuenta/suscripción.

**Architecture:** Gestor de perfiles: cada perfil es una carpeta bajo `datos/perfiles/<app>/<nombre>`. Al lanzar, se construye un comando `cmd` con `set "VAR=..."` apuntando las variables de entorno de la app (CLAUDE_CONFIG_DIR / CODEX_HOME / XDG_CONFIG_HOME+XDG_DATA_HOME) a esa carpeta, y se abre en Windows Terminal (fallback conhost). Las apps se definen en un registro built-in sobrescribible desde `config.toml`.

**Tech Stack:** Rust estable, eframe/egui (GUI), serde+toml (config), anyhow (errores), rfd (selector de archivos), tempfile (tests).

**Spec:** `docs/superpowers/specs/2026-12-15-dual-apps-manager-design.md`

## Global Constraints

- Windows únicamente (v1). Código portable donde sea trivial; `#[cfg(windows)]` solo si es imprescindible.
- Nombres de identificadores en código en inglés; textos de UI en español.
- Nunca modificar/mover la configuración global de las apps (`~/.claude`, `~/.codex`, `~/.config/opencode`...). Solo leer/copiar.
- Nunca commitear `datos/` (contiene credenciales). Debe estar en `.gitignore` desde el Task 1.
- Todas las rutas incrustadas en comandos generados van entre comillas dobles.
- `CODEX_HOME`/carpeta del perfil debe existir antes de lanzar: el lanzador hace `create_dir_all` siempre.
- Placeholder exacto de sustitución: `{profile_dir}` (llaves included).
- Variable de entorno de override de carpeta de datos: `DUALES_DATA_DIR`.
- Toolchain: Rust NO está instalado en la máquina; el Task 1 lo instala (rustup).

## Review Focus

1. Rutas con espacios o acentos (carpeta del perfil, workdir, exe) → el comando generado debe citar todo; un lanzador que parte comillas es el fallo más probable. Test en Task 6 (build con espacios).
2. Carpeta del perfil inexistente al lanzar codex → `CODEX_HOME` inválido. Test en Task 6 (launch crea el directorio en dry-run).
3. Herramienta no instalada → la GUI debe mostrar "no detectado" sin panic. Test en Task 4 (None) + verificación manual Task 7.
4. Nombre de perfil con path traversal (`..`, `/`, `\`, `:`) → borrar/renombrar podría salirse de `perfiles/`. Test en Task 5.
5. `config.toml` inexistente o corrupto → la app debe arrancar con defaults, no crash. Test en Task 3.

---

### Task 1: Toolchain + scaffold del proyecto

**Files:**
- Create: `Cargo.toml`, `src/main.rs`, `.gitignore`

**Interfaces:**
- Produces: proyecto `duales` compilable con ventana egui vacía (los tasks siguientes añaden módulos a `src/`).

- [ ] **Step 1: Instalar Rust (requiere descarga; pedir confirmación al usuario)**

Run: `winget install --id Rustlang.Rustup -e` (o descargar `rustup-init.exe` de https://rustup.rs). Abrir terminal nueva y verificar.
Expected: `cargo --version` y `rustc --version` imprimen versiones.

- [ ] **Step 2: Crear proyecto y dependencias**

```powershell
cargo init --name duales
cargo add eframe serde --features derive
cargo add toml anyhow rfd
cargo add --dev tempfile
```

- [ ] **Step 3: `.gitignore`**

Crear `.gitignore` con: `/target`, `/datos`.

- [ ] **Step 4: Ventana mínima en `src/main.rs`**

`fn main()` con `eframe::run_native` que abre una ventana titulada "Dual Apps Manager" con un label de prueba. Sin lógica.

- [ ] **Step 5: Verificar**

Run: `cargo build` y `cargo test`
Expected: compila sin errores; tests pasan (aún no hay tests propios).

- [ ] **Step 6: Commit**

```bash
git init
git add -A
git commit -m "chore: scaffold proyecto duales con eframe"
```

---

### Task 2: Registro de apps (`src/registry.rs`)

**Files:**
- Create: `src/registry.rs`
- Modify: `src/main.rs` (declarar `mod registry;`)

**Interfaces:**
- Produces:
  ```rust
  pub struct AppDef {
      pub id: String,
      pub name: String,
      pub exe: String,
      pub env: BTreeMap<String, String>,   // valores pueden contener {profile_dir}
      pub login_check: String,             // puede contener {profile_dir}
      pub copy_from: Vec<String>,          // puede contener ~
  }
  pub fn builtin_apps() -> Vec<AppDef>
  pub fn apply_overrides(base: Vec<AppDef>, overrides: Vec<AppDef>) -> Vec<AppDef> // merge por id
  pub fn resolve_env(app: &AppDef, profile_dir: &Path) -> BTreeMap<String, String>
  pub fn resolve_path(template: &str, profile_dir: &Path) -> PathBuf
  ```

- [ ] **Step 1: Tests fallidos en `src/registry.rs` (módulo `tests`)**

Tests con los valores exactos del spec:
- `builtins_tienen_tres_apps`: ids == ["claude", "codex", "opencode"] en ese orden.
- `claude_env_exacto`: `claude.env` == {"CLAUDE_CONFIG_DIR": "{profile_dir}"}, `login_check` == "{profile_dir}/.credentials.json", `copy_from` == ["~/.claude", "~/.claude.json"], `exe` == "claude".
- `codex_env_exacto`: `codex.env` == {"CODEX_HOME": "{profile_dir}"}, `login_check` == "{profile_dir}/auth.json", `copy_from` == ["~/.codex"].
- `opencode_env_exacto`: `opencode.env` == {"XDG_CONFIG_HOME": "{profile_dir}/config", "XDG_DATA_HOME": "{profile_dir}/data"}, `login_check` == "{profile_dir}/data/opencode/auth.json", `copy_from` == ["~/.config/opencode", "~/.local/share/opencode"].
- `resolve_env_sustituye_placeholder`: con profile_dir = `C:\datos\perfiles\claude\trabajo`, el valor resuelto es esa ruta literal.
- `override_reemplaza_por_id`: override con id "claude" y env distinto reemplaza la entry de claude; un id desconocido se añade al final.

- [ ] **Step 2: Run para verificar fallo**

Run: `cargo test registry`
Expected: FAIL (no compila / funciones no definidas).

- [ ] **Step 3: Implementar `src/registry.rs`**

`builtin_apps()` con los tres AppDef exactos del spec. `apply_overrides` busca por id y reemplaza completo si existe, si no empuja al final. `resolve_env`/`resolve_path` sustituyen `{profile_dir}` por `profile_dir` como string (sin normalizar).

- [ ] **Step 4: Run para verificar paso**

Run: `cargo test registry`
Expected: PASS (6 tests).

- [ ] **Step 5: Commit**

```bash
git add src/registry.rs src/main.rs
git commit -m "feat: registro de apps built-in con overrides"
```

---

### Task 3: Config y carpeta de datos (`src/config.rs`)

**Files:**
- Create: `src/config.rs`
- Modify: `src/main.rs` (`mod config;`)

**Interfaces:**
- Consumes: `AppDef` de Task 2.
- Produces:
  ```rust
  pub struct Profile { pub app: String, pub name: String, pub last_workdir: Option<PathBuf> }
  pub struct Config {
      pub data_dir: PathBuf,
      pub app_overrides: Vec<AppDef>,
      pub profiles: Vec<Profile>,
  }
  pub fn data_dir() -> PathBuf                       // DUALES_DATA_DIR si existe, si no ./datos
  pub fn load(path: &Path) -> Result<Config>          // archivo inexistente → default; corrupto → error claro
  pub fn save(cfg: &Config, path: &Path) -> Result<()>
  pub fn profile_dir(data_dir: &Path, app: &str, name: &str) -> PathBuf  // data_dir/perfiles/<app>/<name>
  ```

- [ ] **Step 1: Tests fallidos (`src/config.rs` módulo `tests`, con `tempfile::TempDir`)**

- `load_inexistente_devuelve_default`: load sobre ruta inexistente → Ok, `profiles` vacío, `data_dir` == passed.
- `roundtrip_save_load`: guardar config con 2 perfiles y 1 override de app, recargar, comparar igualdad (derivar `PartialEq` en `Config`/`Profile`).
- `profile_dir_une_rutas`: `profile_dir("D:/datos", "claude", "trabajo")` == `D:/datos/perfiles/claude/trabajo`.
- `data_dir_respeta_env`: con `DUALES_DATA_DIR` puesto (usar `std::env::set_var` en test único o inyectar el valor como parámetro de una función `data_dir_from(opt: Option<&str>)`), devuelve esa ruta.

- [ ] **Step 2: Run para verificar fallo**

Run: `cargo test config`
Expected: FAIL.

- [ ] **Step 3: Implementar `src/config.rs`**

`Config` serializable con serde (campo `data_dir` no serializado o sí, decisión del implementer; los perfiles y overrides sí). `load`: si el archivo no existe devuelve `Config::default()` con el `data_dir` dado; si TOML es inválido devuelve `anyhow::Error` con el nombre del archivo. `save` crea directorios padre. Para testeabilidad, `data_dir_from(env_value: Option<&String>) -> PathBuf` y `data_dir()` la envuelve con `std::env::var("DUALES_DATA_DIR")`.

- [ ] **Step 4: Run para verificar paso**

Run: `cargo test config`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/config.rs src/main.rs
git commit -m "feat: config TOML y carpeta de datos"
```

---

### Task 4: Detección de exes (`src/discovery.rs`)

**Files:**
- Create: `src/discovery.rs`
- Modify: `src/main.rs` (`mod discovery;`)

**Interfaces:**
- Consumes: —
- Produces:
  ```rust
  pub fn find_exe(name: &str) -> Option<PathBuf>                    // PATH + %APPDATA%\npm
  pub fn find_exe_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf>  // núcleo testeable
  ```

- [ ] **Step 1: Tests fallidos (`src/discovery.rs` módulo `tests`)**

Con `tempfile` crear un dir con archivos fake `claude.cmd` y `codex.exe`:
- `encuentra_cmd_en_dirs`: `find_exe_in("claude", &[dir])` == Some(dir/claude.cmd).
- `prioriza_extensiones`: con `fake.exe` y `fake.cmd` en el mismo dir, devuelve el `.exe`.
- `no_encuentra_inexistente`: `find_exe_in("nope", &[dir])` == None.
- Extensiones probadas en orden: `""` (solo si es archivo), `.exe`, `.cmd`, `.bat`.

- [ ] **Step 2: Run para verificar fallo**

Run: `cargo test discovery`
Expected: FAIL.

- [ ] **Step 3: Implementar `src/discovery.rs`**

`find_exe_in` recorre `dirs` × extensiones y devuelve el primer archivo existente. `find_exe` compone: `std::env::split_paths(&var("PATH"))` + `%APPDATA%\npm` (en Windows) y llama a `find_exe_in`.

- [ ] **Step 4: Run para verificar paso**

Run: `cargo test discovery`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/discovery.rs src/main.rs
git commit -m "feat: detección de exes en PATH y npm"
```

---

### Task 5: Perfiles — CRUD y estado (`src/profiles.rs`)

**Files:**
- Create: `src/profiles.rs`
- Modify: `src/main.rs` (`mod profiles;`)

**Interfaces:**
- Consumes: `AppDef`, `resolve_path` (Task 2); `profile_dir` (Task 3).
- Produces:
  ```rust
  pub fn validate_name(name: &str) -> Result<()>   // Err si vacío o contiene / \ : o es "."/".."
  pub fn create(perfiles_root: &Path, app: &str, name: &str) -> Result<PathBuf>  // crea dir
  pub fn rename(perfiles_root: &Path, app: &str, old: &str, new: &str) -> Result<PathBuf>
  pub fn delete(perfiles_root: &Path, app: &str, name: &str) -> Result<()>      // remove_dir_all SOLO dentro de perfiles_root
  pub fn is_logged_in(login_check_path: &Path) -> bool   // existe && len > 0
  pub fn copy_existing_config(app: &AppDef, profile_dir: &Path) -> Result<Vec<PathBuf>>  // copia copy_from (expandiendo ~); devuelve las fuentes copiadas; fuente inexistente se omite
  ```

- [ ] **Step 1: Tests fallidos (`src/profiles.rs` módulo `tests`, con `tempfile`)**

- `rechaza_nombres_peligrosos`: validate_name Err para `""`, `".."`, `"a/b"`, `"a\\b"`, `"a:b"`, `"."`.
- `create_crea_directorio`: create devuelve la ruta y el dir existe.
- `delete_solo_dentro_de_root`: delete de perfil existente borra su dir; delete con nombre `".."` devuelve Err sin tocar nada.
- `rename_mueve_directorio`: rename deja el dir en la nueva ruta y el viejo ya no existe.
- `is_logged_in_detecta_vacio`: archivo inexistente → false; vacío → false; con contenido → true.
- `copy_existing_config_copia_y_omite`: con app fake cuyo `copy_from` = [archivo existente, archivo inexistente], solo copia el existente y devuelve su ruta.

- [ ] **Step 2: Run para verificar fallo**

Run: `cargo test profiles`
Expected: FAIL.

- [ ] **Step 3: Implementar `src/profiles.rs`**

`delete`/`rename` canonicalizan la ruta destino y verifican que está bajo `perfiles_root` canonicalizado antes de operar (guarda contra traversal). `copy_existing_config` expande `~` al home del usuario (`dirs` no hace falta; usar `std::env::var("USERPROFILE")` en Windows), copia archivos y directorios de forma recursiva (walkdir inline o recursión manual).

- [ ] **Step 4: Run para verificar paso**

Run: `cargo test profiles`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/profiles.rs src/main.rs
git commit -m "feat: CRUD de perfiles, estado de login y copia de config"
```

---

### Task 6: Constructor de lanzamiento (`src/launcher.rs`)

**Files:**
- Create: `src/launcher.rs`
- Modify: `src/main.rs` (`mod launcher;`)

**Interfaces:**
- Consumes: `AppDef`, `resolve_env` (Task 2).
- Produces:
  ```rust
  pub struct LaunchPlan { pub program: String, pub args: Vec<String> }
  pub fn env_prefix(envs: &BTreeMap<String, String>) -> String
      // → `set "K=V" && set "K2=V2" && ` (orden estable, BTreeMap)
  pub fn build_plan(app: &AppDef, exe: &Path, profile_dir: &Path, workdir: &Path, wt_available: bool) -> LaunchPlan
  pub fn launch(plan: &LaunchPlan, profile_dir: &Path) -> Result<()>
      // 1) create_dir_all(profile_dir)  2) spawn(plan); si DUALES_DRY_RUN=1 no spawna y devuelve Ok
  ```

- [ ] **Step 1: Tests fallidos (`src/launcher.rs` módulo `tests`)**

- `env_prefix_ordena_y_cita`: envs {"B":"2","A":"1"} → `set "A=1" && set "B=2" && `.
- `plan_con_wt`: con `wt_available=true`, program == "wt.exe" y args contienen `-d`, el workdir citado, `new-tab`, `--title`, `"<App> · <perfil>"`... (el título se pasa como arg único), `cmd`, `/k` y un cmdline final que contiene `set "CLAUDE_CONFIG_DIR="<profile_dir>"` y el exe citado.
- `plan_sin_wt_fallback_cmd`: program == "cmd.exe", args contienen `start`, y el cmdline final con el env prefix.
- `plan_cita_rutas_con_espacios`: profile_dir = `C:\mi datos\claude trabajo` → el cmdline cita la ruta completa entre comillas y no parte el argumento.
- `launch_crea_carpeta_en_dry_run`: con `DUALES_DRY_RUN=1` y profile_dir inexistente, launch devuelve Ok y la carpeta existe después.

- [ ] **Step 2: Run para verificar fallo**

Run: `cargo test launcher`
Expected: FAIL.

- [ ] **Step 3: Implementar `src/launcher.rs`**

Formato del cmdline final: `"{env_prefix}&& \"{exe}\""` pasado como único arg después de `cmd /k` (wt) o de `start "" cmd /k` (fallback). `wt_available` se decide en `launch` comprobando `wt.exe` en PATH (inyectar como parámetro para testeabilidad, como hace `build_plan`). Todas las rutas con `format!("\"{}\"", ruta)`.

- [ ] **Step 4: Run para verificar paso**

Run: `cargo test launcher`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/launcher.rs src/main.rs
git commit -m "feat: construcción de comando de lanzamiento con wt/cmd"
```

---

### Task 7: GUI egui (`src/ui.rs` + `src/main.rs`)

**Files:**
- Create: `src/ui.rs`
- Modify: `src/main.rs` (AppState + `mod ui;`)

**Interfaces:**
- Consumes: todo lo anterior (`registry`, `config`, `discovery`, `profiles`, `launcher`).
- Produces: `struct AppState` con `config: Config`, `apps: Vec<AppDef>`, `selected_app: Option<usize>`, `selected_profile: Option<usize>`, `detected: HashMap<String, Option<PathBuf>>`, estados de diálogos; y `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)` como implementación de `eframe::App` (API eframe 0.38: los paneles se muestran con `.show(ui, ...)` dentro de un `Ui`).

- [ ] **Step 1: Implementar `AppState` y pantalla principal**

Panel izquierdo `egui::SidePanel::left` con árbol (apps → perfiles, usando `ui.selectable_value`). Panel central con la lista de perfiles de la app seleccionada: nombre, badge de estado (`is_logged_in` sobre `resolve_path(login_check, profile_dir)`), botones Lanzar / Renombrar / Eliminar. Barra superior: botón "Nuevo perfil", botón "Actualizar detección" (rellena `detected` con `find_exe` por cada app; las no detectadas se muestran en gris con "no instalada").

- [ ] **Step 2: Diálogos**

- Nuevo perfil: texto para nombre + checkbox "copiar configuración existente" → `profiles::create` + opcional `copy_existing_config` + `config::save`.
- Renombrar: campo inline → `profiles::rename` + actualizar `config.profiles` + save.
- Eliminar: confirmación ("¿Eliminar perfil y sus datos?") → `profiles::delete` + quitar de config + save.
- Lanzar: campo workdir con botón "Examinar..." (`rfd::FileDialog::pick_folder`), prellenado con `last_workdir`; al lanzar: `build_plan` + `launch` + guardar `last_workdir` + save. Si el exe no está detectado, botón deshabilitado con tooltip.

- [ ] **Step 3: Verificar compilación y ejecución**

Run: `cargo build` y `cargo run`
Expected: ventana abre; verificar manualmente: (a) crear perfil "trabajo" de Claude, (b) aparece en el árbol con estado "sin iniciar sesión", (c) renombrar y eliminar funcionan, (d) con una app no instalada aparece "no instalada" sin crash, (e) lanzar un perfil abre Windows Terminal con el título correcto (verificar también que la carpeta del perfil se creó).

- [ ] **Step 4: Commit**

```bash
git add src/ui.rs src/main.rs
git commit -m "feat: GUI egui con perfiles, detección y lanzamiento"
```

---

### Task 8: Pulido + documentación

**Files:**
- Modify: `src/ui.rs`, `README.md` (create), `AGENTS.md` (update)

**Interfaces:**
- Consumes: todo lo anterior.

- [ ] **Step 1: Manejo de errores visible**

Los `Result` de las acciones de UI (crear/borrar/lanzar/copiar) se muestran en un banner de error en la ventana (no `unwrap`). Probar manualmente forzando un error (ej. borrar config.toml a mitad de una sesión y renombrar).

- [ ] **Step 2: README.md**

Qué es, instalación (rustup), uso básico (crear perfil → lanzar → login primera vez), tabla de variables de entorno, dónde viven los perfiles (`datos/`), y advertencia de no commitear `datos/`.

- [ ] **Step 3: Actualizar AGENTS.md**

Marcar el estado del proyecto como implementado y reflejar cualquier desviación del diseño ocurrida durante la ejecución.

- [ ] **Step 4: Verificación final completa**

Run: `cargo test && cargo clippy -- -D warnings && cargo fmt --check`
Expected: todo verde.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "docs: README y pulido de errores"
```