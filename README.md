# Dual Apps Manager (Aplicaciones Duales)

Gestor de escritorio para **Windows** (Rust + egui) que te permite ejecutar varias
herramientas de programación con IA a la vez, cada una con su propia cuenta o
suscripción: **Claude Code**, **Codex CLI** y **OpenCode**. Además escanea todas
las apps instaladas en tu PC y te permite duplicar las que lo permiten
(navegadores con perfiles nativos, resto con redirección de datos best-effort).

Cada "perfil" es una carpeta aislada; al lanzar un perfil, el gestor fija las
variables de entorno de la herramienta hacia esa carpeta y abre Windows Terminal.
Es la equivalente en escritorio CLI de las "aplicaciones duales" de Xiaomi.

## Instalación

Requiere [Rust](https://rustup.rs) (toolchain estable):

```powershell
winget install --id Rustlang.Rustup -e   # o rustup-init.exe desde rustup.rs
```

Compilar y ejecutar:

```powershell
cargo build --release
cargo run
```

## Uso básico

1. Abre la aplicación. Las herramientas instaladas aparecen marcadas con ✓ en la
   barra superior (se detectan en el PATH y en `%APPDATA%\npm`).
2. Selecciona una app en el panel izquierdo y pulsa **➕ Nuevo perfil** (puedes
   marcar "Copiar configuración existente" para arrancar desde tu configuración
   actual).
3. Pulsa **Lanzar**, elige el directorio de trabajo del proyecto y acepta.
4. La primera vez, la herramienta pedirá login: inicia sesión con la cuenta que
   quieras usar en ese perfil. Queda guardada en la carpeta del perfil.
5. Repite con otro perfil para tener otra cuenta. Puedes tener varias a la vez,
   cada una en su terminal.

## Apps instaladas

La barra superior tiene dos vistas:

- **Herramientas CLI** — Claude Code, Codex CLI y OpenCode con perfiles
  totalmente aislados (extensible vía `datos/config.toml`).
- **Apps instaladas** — escanea el registro de Windows (HKLM 64/32-bit + HKCU)
  y lista todas las apps con su categoría de duplicabilidad:

| Categoría | Qué significa |
|---|---|
| 🟢 Duplicable (aislado) | Coincide con una herramienta conocida; se gestiona en "Herramientas CLI" |
| 🔵 Perfiles nativos | Navegadores Chromium: duplica con `--user-data-dir` (aislamiento total) |
| 🟡 Best-effort | Redirige `APPDATA`/`LOCALAPPDATA`/`TEMP` al perfil. Muchas apps (sobre todo Electron) aíslan sus datos; algunas pueden compartir configuración del registro o rechazar una segunda instancia |
| ⚪ Sin ejecutable | El registro solo apunta a un icono del sistema: no duplicable |

En apps best-effort y de perfiles nativos el flujo es el mismo: selecciona la
app → **➕ Nuevo perfil** → **Lanzar**. La búsqueda filtra la lista por nombre.

**Limitaciones:** solo se escanea el registro (no atajos del menú Inicio ni
apps de la Store/UWP); "best-effort" no es garantía — cada app se comporta de
una manera; duplicar *cualquier* app con garantía real requeriría sandboxing
(fuera del alcance de la v1.5).

## Dónde viven los perfiles

Por defecto en `./datos` (carpeta del proyecto), o en la ruta indicada por la
variable de entorno `DUALES_DATA_DIR`:

```
datos/
  config.toml            # registro de apps y perfiles
  perfiles/
    claude/trabajo/      # CLAUDE_CONFIG_DIR apunta aquí
    codex/cuenta2/       # CODEX_HOME apunta aquí
    opencode/personal/
      config/            # XDG_CONFIG_HOME
      data/              # XDG_DATA_HOME
```

⚠️ **`datos/` contiene credenciales. Está en `.gitignore`: no lo subas a ningún
repositorio ni lo compartas.**

## Variables de entorno por herramienta

| Herramienta | Variables | Default | Login check |
|---|---|---|---|
| Claude Code | `CLAUDE_CONFIG_DIR` | `~/.claude` | `<perfil>\.credentials.json` |
| Codex CLI | `CODEX_HOME` | `~/.codex` | `<perfil>\auth.json` |
| OpenCode | `XDG_CONFIG_HOME` + `XDG_DATA_HOME` | `~/.config`, `~/.local/share` | `<perfil>\data\opencode\auth.json` |

## Añadir otra herramienta

Edita `datos/config.toml` y añade una entrada `[[apps]]` (el `id` sobrescribe una
app built-in con el mismo id; un id nuevo la añade):

```toml
[[apps]]
id = "mi-herramienta"
name = "Mi Herramienta"
exe = "mi-herramienta"
env = { MI_CONFIG_DIR = "{profile_dir}" }
login_check = "{profile_dir}/auth.json"
copy_from = ["~/.mi-herramienta"]
```

`{profile_dir}` se sustituye por la ruta absoluta de la carpeta del perfil al
lanzar. No hace falta recompilar.

## Desarrollo

```powershell
cargo test                    # tests
cargo clippy -- -D warnings   # lint
cargo fmt                     # formato
```

Diseño y plan en `docs/superpowers/`. Guía para agentes de código en
[`AGENTS.md`](AGENTS.md).