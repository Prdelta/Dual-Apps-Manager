# AGENTS.md — Dual Apps Manager (Aplicaciones Duales)

Guía para agentes de código que trabajen en este repositorio.

## Qué es

Gestor de escritorio para **Windows** (Rust + egui) que permite ejecutar varias
herramientas de programación con IA — **Claude Code**, **Codex CLI** y
**OpenCode** — a la vez, cada una con su propia cuenta/suscripción. Cada "perfil"
es una carpeta aislada; al lanzar, el gestor fija las variables de entorno de la
app hacia esa carpeta y abre Windows Terminal. Inspirado en las Dual Apps de
Xiaomi, pero para CLI.

## Stack

- **Lenguaje:** Rust estable (rustup). Verificar con `cargo --version`.
- **GUI:** eframe/egui. Selector de archivos nativo: rfd.
- **Config:** serde + toml (`datos/config.toml`).
- **Errores:** anyhow. **Tests:** módulo `tests` inline + tempfile.

## Comandos

```powershell
cargo build          # compilar
cargo run            # ejecutar la GUI
cargo test           # todos los tests
cargo clippy -- -D warnings   # lint (debe pasar sin warnings)
cargo fmt --check     # formato
```

## Estructura

```
src/main.rs      — entrada eframe, AppState
src/registry.rs  — AppDef, apps built-in, overrides TOML, sustitución {profile_dir}
src/config.rs    — Config TOML, carpeta de datos, CRUD de listas
src/discovery.rs — detección de exes (PATH + %APPDATA%\npm)
src/profiles.rs  — CRUD perfiles, validación nombres, login status, copiar config
src/launcher.rs  — construcción comando wt/cmd + lanzamiento
src/ui.rs        — pantallas egui
datos/           — (gitignore) config.toml + perfiles/<app>/<nombre>/ con credenciales
docs/superpowers/specs/  — diseño aprobado
docs/superpowers/plans/  — plan de implementación
```

## Modelo de datos

- Carpeta de datos: `DUALES_DATA_DIR` si existe, si no `./datos`.
- `datos/config.toml`: overrides de apps (`[[apps]]`) y perfiles (`[[profiles]]`).
- Ruta de perfil: `datos/perfiles/<app>/<nombre>`.
- Placeholder `{profile_dir}` se sustituye por la ruta absoluta del perfil al lanzar.

## Variables de entorno por app (verificado 2026-12)

| App | Variables | Default | Login check |
|---|---|---|---|
| Claude Code | `CLAUDE_CONFIG_DIR` | `~/.claude` | `<perfil>\.credentials.json` |
| Codex CLI | `CODEX_HOME` | `~/.codex` | `<perfil>\auth.json` |
| OpenCode | `XDG_CONFIG_HOME` + `XDG_DATA_HOME` | `~/.config`, `~/.local/share` | `<perfil>\data\opencode\auth.json` |

`CODEX_HOME` debe existir antes de lanzar: el lanzador hace `create_dir_all` siempre.

## Convenciones

- Identificadores de código en **inglés**; textos de UI en **español**.
- Windows-first. `#[cfg(windows)]` solo si es imprescindible.
- TDD: test fallido → implementar → pasar → commit. Commits frecuentes y atómicos.
- Todas las rutas incrustadas en comandos generados van **entre comillas dobles**.
- Lanzamiento: preferir `wt.exe` (Windows Terminal); fallback: spawn directo
  del exe en consola nueva (los wrappers `.cmd/.bat` también van directos).
- Modo de prueba de lanzamiento: `DUALES_DRY_RUN=1` evita el spawn real.
- Todo cambio en `Cargo.toml` debe commitear el `Cargo.lock` regenerado
  (si no, los builds `--locked`/`--frozen` fallan).

## Guardarraíles (importantes)

- **Nunca** modificar ni mover la configuración global de las apps
  (`~/.claude`, `~/.codex`, `~/.config/opencode`...). Solo leer/copiar.
- **Nunca** commitear `datos/` (contiene credenciales). Debe estar en `.gitignore`.
- Validar nombres de perfil: rechazar `..`, `/`, `\`, `:` y vacíos antes de
  crear/borrar/renombrar (evita path traversal fuera de `perfiles/`).
- No usar `unwrap` en acciones de UI; mostrar errores en un banner.

## Estado del proyecto

- [x] Diseño aprobado → `docs/superpowers/specs/2026-12-15-dual-apps-manager-design.md`
- [x] Plan de implementación → `docs/superpowers/plans/2026-12-15-dual-apps-manager.md`
- [x] Toolchain Rust instalado (rustup 1.100.1, stable-x86_64-pc-windows-msvc)
- [x] Implementación (Tasks 1–8) — 37 tests, clippy y fmt limpios
- [x] Review final independiente + pasada de corrección (workdir del fallback, spawn directo de .cmd/.bat)
- [x] Extensión "Apps instaladas" (E1–E4) → spec/plan `2026-12-15-installed-apps-extension` — 57 tests, clippy y fmt limpios
- [ ] Verificación manual de GUI por el usuario (checklist del plan, Task 7 step 3 + duplicar apps instaladas)

### Desviaciones del diseño

- eframe/egui 0.38: el trait `App` usa `fn ui(&mut self, ui: &mut egui::Ui, frame)`;
  los paneles son un tipo único `Panel::left/top/...` con `default_size()`
  (ya no existen `SidePanel`/`TopBottomPanel`).
- Fallback sin Windows Terminal: spawn directo del exe con el entorno del perfil +
  `CREATE_NEW_CONSOLE` (en vez de `cmd /c start`, cuya citación se rompe con
  `&&` y rutas con espacios). Los wrappers `.cmd/.bat` también se spawnean
  directamente: CreateProcess los ejecuta sin envoltorio (verificado por probe
  empírico con rutas que contienen espacios; el envoltorio `cmd /c "<exe>"` se
  eliminó porque Rust escapa las comillas internas como `\"` y cmd no lo entiende).
- `AppState` vive en `src/ui.rs` (no en `main.rs`) para mantener `main.rs` pequeño.
- Extensión apps instaladas: `InstalledApp.source`/`RegSource` eliminados
  (clippy dead_code sin lector — YAGNI). El escaneo del registro es lazy:
  corre al abrir la vista "Apps instaladas" por primera vez y con "Re-escanear"
  (no penaliza el arranque ni los tests).

## Fuera de alcance (v1.5)

Duplicación real con garantías de cualquier app GUI (sandboxing/inyección DLL),
bandeja del sistema, exportar/importar perfiles, soporte multiplataforma
(macOS/Linux), apps del menú Inicio/Store (UWP/.lnk). Todo v2.