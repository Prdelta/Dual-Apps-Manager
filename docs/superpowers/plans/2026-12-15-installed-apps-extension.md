# Extensión v1.5 — Apps instaladas: Plan de Implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mostrar todas las apps instaladas del PC (registro Windows) con su categoría de duplicabilidad y permitir duplicar las que se puedan (aislado / perfiles nativos / best-effort).

**Architecture:** Módulo `system.rs` enumera el registro (winreg) y categoriza cada app. Las apps del sistema se convierten en `AppDef` dinámicas en runtime (slug como id) que fluyen por la maquinaria de perfiles/lanzamiento existente. `AppDef` gana `args: Vec<String>` (navegadores Chromium → `--user-data-dir {profile_dir}`); best-effort → `APPDATA`/`LOCALAPPDATA`/`TEMP`/`TMP` redirigidos al perfil. UI: vista con pestañas (selección simple) "Herramientas CLI" / "Apps instaladas".

**Tech Stack:** winreg 0.56 (registro), eframe/egui 0.38, resto sin cambios.

**Spec:** `docs/superpowers/specs/2026-12-15-installed-apps-extension-design.md`

## Global Constraints

- Windows únicamente; identifiers en inglés, UI en español.
- Nunca modificar la config global de las apps; solo leer registro y copiar/crear carpetas bajo `datos/`.
- Nombres de perfil/app-id pasan por `validate_name` (slug sin `/ \ : . ..`).
- El cmdline de wt nunca empieza con comilla (guarda `set "DUALES_LAUNCH=1" && ` cuando no hay env).
- Commits atómicos con suite verde (nunca commit sin tests en verde).
- Toolchain: `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"` en cada shell.

## Review Focus

1. Valores de registro raros (tipos mixtos, REG_EXPAND_SZ sin expandir, claves ausentes) → la enumeración no debe panicar; descarta lo ilegible. Test: `enumeracion_real_devuelve_apps` + filtros de tipo.
2. `DisplayIcon` con comas o rutas no absolutas (`shell32.dll,12`) → parseo y categoría ⚪ correctos. Tests E1 (`parse_display_icon_*`, `categorize_sin_ejecutable`).
3. Colisión de slugs entre apps de nombre similar → ids únicos; perfiles de una app no se mezclan con otra. Test E1 (`slug_unico_*`).
4. Lanzamiento de navegador sin env → el cmdline no empieza con comilla. Test E2 (`cmdline_sin_env_prefijo_set`).
5. Best-effort con subcarpetas inexistentes (`{profile_dir}/AppData/Roaming`) → el lanzamiento no falla (las apps las crean); `launch` solo exige `profile_dir` y `workdir`. Test E2/manual E3.

---

### Task E1: `src/system.rs` — enumeración + categorización

**Files:**
- Create: `src/system.rs`
- Modify: `src/main.rs` (`mod system;`), `Cargo.toml` (winreg ya agregado)

**Interfaces:**
- Produces:
  ```rust
  pub enum RegSource { Hklm64, Hklm32, Hkcu }
  pub struct InstalledApp {
      pub name: String,
      pub version: Option<String>,
      pub publisher: Option<String>,
      pub exe: Option<PathBuf>,
      pub source: RegSource,
  }
  pub fn enumerate_installed() -> Vec<InstalledApp>
  pub fn parse_display_icon(raw: &str) -> Option<PathBuf>
  pub fn slugify(name: &str) -> String
  pub enum Category { Aislado, PerfilesNativos, BestEffort, SinEjecutable }
  pub fn categorize(app: &InstalledApp, known: &[crate::registry::AppDef]) -> Category
  ```

- [ ] **Step 1: Tests fallidos** (`parse_display_icon_ruta_con_indice`, `parse_display_icon_solo_ruta`, `parse_display_icon_ruta_con_coma`, `parse_display_icon_vacio` → None para `""`; `slugify_basico` (`"Claude Code"`→`claude-code`, `"  Mi App 2.0!"`→`mi-app-2-0`, `"://"`→`app`); `slug_unico` (dos names que colapsan al mismo slug generan ids distintos con sufijo — vía función `unique_slug(name, taken: &[String]) -> String`); `categorize_navegadores_chromium` (chrome.exe/msedge.exe → PerfilesNativos); `categorize_conocida_aislada` (exe stem = exe de un AppDef conocido → Aislado); `categorize_sin_ejecutable` (exe None y exe relativo `shell32.dll` → SinEjecutable); `categorize_best_effort_por_defecto` (Discord con exe absoluto → BestEffort); `enumeracion_real_devuelve_apps` (no vacío, todos con name no vacío)).
- [ ] **Step 2: Run** → `cargo test system` FAIL (compila: tipos/funciones no definidas).
- [ ] **Step 3: Implementar** `src/system.rs`. winreg: `RegKey::predef(HKEY_LOCAL_MACHINE)` ×2 (rutas 64 y WOW6432Node) + `HKEY_CURRENT_USER`; `open_subkey_with_flags(..., KEY_READ)`; por subclave: `DisplayName` obligatorio, `SystemComponent==1` descarta, `DisplayVersion`/`Publisher` opcionales, `DisplayIcon` → `parse_display_icon` filtrando `is_absolute()`. Dedupe por (nombre lower, versión) con `HashSet`; sort por nombre. Orden de `categorize`: SinEjecutable (exe None/no absoluto) → Aislado (stem case-insensitive == exe de alguna AppDef conocida) → PerfilesNativos (stem ∈ {chrome, msedge, brave, opera, vivaldi, chromium}) → BestEffort. `slugify`: no-alfa → `-`, colapsar, trim, lowercase; vacío → `app`. `unique_slug`: itera sufijando `-2`, `-3`…
- [ ] **Step 4: Run** → `cargo test system` PASS (9 tests).
- [ ] **Step 5: Commit** `git add src/system.rs src/main.rs Cargo.toml Cargo.lock docs/; git commit -m "feat: enumeración y categorización de apps instaladas del registro"`

---

### Task E2: `AppDef.args` + launcher con args y guarda de cmdline

**Files:**
- Modify: `src/registry.rs` (campo `args`), `src/launcher.rs`

**Interfaces:**
- Consumes: `AppDef`, `resolve_env`.
- Produce: `AppDef.args: Vec<String>` (serde `default`, placeholder `{profile_dir}`); `resolve_args(app, profile_dir) -> Vec<String>`; `LaunchPlan.args` con args resueltos en el fallback; cmdline wt = `[env_prefix | guarda] + quote(exe) + args citados`.

- [ ] **Step 1: Tests fallidos** (`resolve_args_sustituye`: args `["--user-data-dir", "{profile_dir}"]` → ruta resuelta; `plan_con_wt_incluye_args`: cmdline contiene `"--user-data-dir"` y el dir del perfil citado; `cmdline_sin_env_prefijo_set`: def con env vacío → cmdline empieza con `set "DUALES_LAUNCH=1" && `; `plan_fallback_lleva_args`: LaunchPlan.args == args resueltos; built-ins siguen con args vacíos).
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implementar**: campo `args` con `#[serde(default)]` en AppDef + built-ins `args: vec![]`; `resolve_args` en registry.rs (sustituye `{profile_dir}`); launcher: `cmdline()` arma `env_prefix | set-guarda + quote(exe) + cada arg citado`; `build_plan` fallback pone `args: resolve_args(...)`.
- [ ] **Step 4: Run** → `cargo test` suite completa PASS (nuevos + 37 anteriores; actualizar tests existentes que construyen AppDef literal con el nuevo campo).
- [ ] **Step 5: Commit** `git commit -m "feat: args por app en registro y launcher (navegadores --user-data-dir)"`

---

### Task E3: UI — pestañas y vista "Apps instaladas"

**Files:**
- Modify: `src/ui.rs`, `src/system.rs` (`app_def_for_installed`)

**Interfaces:**
- Produce: `app_def_for_installed(app: &InstalledApp) -> AppDef` (id = unique_slug; Chromium → args `--user-data-dir {profile_dir} --no-first-run --no-default-browser-check`, env vacío; resto → env best-effort `APPDATA={profile_dir}/AppData/Roaming`, `LOCALAPPDATA={profile_dir}/AppData/Local`, `TEMP`/`TMP`=`{profile_dir}/Temp`, args vacíos; login_check vacío); `AppState::exe_for(def) -> Option<PathBuf>` (exe absoluto existente → directo; si no, discovery); `is_logged_in` con login_check vacío → "carpeta del perfil no vacía".

- [ ] **Step 1: Tests fallidos** (`app_def_chromium_lleva_args`; `app_def_best_effort_lleva_env`; `app_def_ids_unicos`; `exe_for_directo_vs_discovery` (exe absoluto existente → Some(sin discovery); exe no absoluto → usa discovery con nombre en PATH fake); `login_status_app_sistema_por_carpeta` (login_check vacío + carpeta con archivo → true; vacía → false)).
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implementar lógica** en `system.rs`/`ui.rs` según las firmas.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: UI**: estado `view: Cli | Instaladas` + `search: String` + `selected_system: Option<usize>`; barra de pestañas con `selectable_value`; vista Instaladas: botón "Re-escanear", búsqueda, lista scrollable con `name + badge de categoría` (colores: Aislado=GREEN, PerfilesNativos=BLUE, BestEffort del color ámbar, SinEjecutable=GRAY + botón deshabilitado), panel de detalle (versión, publisher, exe, descripción de la categoría, crear perfil con nombre + lista de perfiles con Lanzar/Eliminar reutilizando los métodos existentes); `all_defs()` une CLI + system defs (id CLI gana colisión); `launch` usa `exe_for`.
- [ ] **Step 6: Verificar** `cargo build` + `cargo run` + smoke (la lista del sistema se puebla; buscar "Discord"/"Chrome"; crear perfil best-effort; lanzar uno Chromium con --user-data-dir y verificar que abre el navegador con perfil nuevo).
- [ ] **Step 7: Commit** `git commit -m "feat: vista de apps instaladas con duplicación best-effort y perfiles de navegador"`

---

### Task E4: Docs + verificación final

**Files:**
- Modify: `README.md`, `AGENTS.md`

- [ ] **Step 1:** README: sección "Apps instaladas" (qué hace cada categoría, limitación ⚪, best-effort no es garantía). AGENTS.md: estado + desviaciones.
- [ ] **Step 2:** `cargo test && cargo clippy -- -D warnings && cargo fmt --check` → todo verde.
- [ ] **Step 3:** Commit `git commit -m "docs: extensión apps instaladas"`