# Dual Apps Manager — Diseño v1

**Fecha:** 2026-12-15
**Estado:** Aprobado en conversación (enfoque A + GUI egui + alcance v1 con "genial")

## Intención y por qué

Gestor de escritorio para Windows, escrito en Rust, que permite ejecutar varias
herramientas de programación con IA (Claude Code, Codex CLI, OpenCode) a la vez,
cada una con su propia cuenta/suscripción. Inspirado en las "aplicaciones duales"
de Xiaomi, pero para herramientas CLI de escritorio.

El problema que resuelve: estas CLI guardan credenciales y configuración en una
carpeta fija (`~/.claude`, `~/.codex`, etc.), lo que impide tener dos cuentas
simultáneamente sin cerrar sesión. Las tres herramientas ya soportan redirigir
esa carpeta por variable de entorno (verificado 2026-12), así que el aislamiento
se logra fijando variables de entorno al lanzar cada proceso.

## Enfoques considerados

- **A. Entorno por proceso (elegido):** lanzar el exe con variables de entorno
  redirigidas a una carpeta por perfil. Ligero, sin inyección, compatible con
  las tres herramientas objetivo. Límite: no sirve para apps GUI que usan mutex
  de instancia única (fuera de alcance en v1).
- **B. Virtualización tipo Sandboxie (descartado para v1):** inyección DLL que
  redirige archivos/registro. Potente pero complejo, inestable y marcado por
  antivirus. El diseño deja la puerta abierta: el lanzador está aislado en su
  propio módulo.
- **C. Aislamiento pesado (descartado):** Windows Sandbox (no persiste: se
  pierde la sesión al cerrar), VMs Hyper-V (pesadas), cuentas Windows separadas
  (require cambiar de sesión).

**GUI:** egui/eframe (Rust puro). Se descartó Tauri porque mezcla un frontend
web; el usuario pidió todo en Rust.

## Goals (v1)

1. Detección automática de `claude`, `codex` y `opencode` (PATH + ubicaciones
   comunes como `%APPDATA%\npm`).
2. Perfiles por app: crear, renombrar, eliminar (vista en árbol).
3. Lanzar un perfil en Windows Terminal con las variables de entorno del perfil
   y el directorio de trabajo elegido (recordado por perfil).
4. Estado de login por perfil (detecta credenciales: ✓ / sin iniciar sesión).
5. Opción "copiar configuración existente" al crear un perfil.
6. Registro de apps extensible vía `config.toml` (añadir apps sin recompilar).

## Non-goals / anti-goals

- No inyección DLL ni sandboxing (v1).
- No apps GUI de escritorio (solo CLI), no bandeja del sistema, no
  exportar/importar perfiles (todo v2).
- Anti-goal: **nunca modificar ni mover la configuración global** de las apps
  (`~/.claude`, `~/.codex`, etc.). Los perfiles son carpetas nuevas; "copiar
  configuración" copia, no mueve.
- Anti-goal: no guardar credenciales fuera de la carpeta de datos, y jamás
  commitearlas.

## Constraints

- Windows únicamente (v1).
- Variables de entorno exactas (verificadas 2026-12):

| App | Variables | Default | Login check |
|---|---|---|---|
| Claude Code | `CLAUDE_CONFIG_DIR` | `~/.claude` | `{perfil}\.credentials.json` |
| Codex CLI | `CODEX_HOME` | `~/.codex` | `{perfil}\auth.json` |
| OpenCode | `XDG_CONFIG_HOME` + `XDG_DATA_HOME` | `~/.config`, `~/.local/share` | `{perfil}\data\opencode\auth.json` |

- `CODEX_HOME` debe existir **antes** de lanzar codex (el lanzador crea la
  carpeta del perfil siempre).
- Rust **no está instalado** en la máquina de desarrollo: el plan empieza
  instalando rustup.
- Rutas con espacios y acentos: siempre entre comillas en los comandos generados.

## Modelo de datos

Carpeta de datos (default `./datos`, configurable con `DUALES_DATA_DIR`):

```
datos/
  config.toml            # registro de apps + perfiles
  perfiles/
    claude/trabajo/      # CLAUDE_CONFIG_DIR apunta aquí
    codex/cuenta2/       # CODEX_HOME apunta aquí
    opencode/personal/
      config/            # XDG_CONFIG_HOME
      data/              # XDG_DATA_HOME
```

`config.toml`:

```toml
# Overrides opcionales de apps (merge por id con las built-in)
[[apps]]
id = "claude"
name = "Claude Code"
exe = "claude"
env = { CLAUDE_CONFIG_DIR = "{profile_dir}" }
login_check = "{profile_dir}/.credentials.json"
copy_from = ["~/.claude", "~/.claude.json"]

# Perfiles
[[profiles]]
app = "claude"
name = "trabajo"
last_workdir = "D:/proyectos/mi-proyecto"   # opcional
```

Apps built-in (definidas en código, sobrescribibles por id desde TOML):

| id | exe | env | copy_from |
|---|---|---|---|
| claude | claude | `CLAUDE_CONFIG_DIR={profile_dir}` | `~/.claude`, `~/.claude.json` |
| codex | codex | `CODEX_HOME={profile_dir}` | `~/.codex` |
| opencode | opencode | `XDG_CONFIG_HOME={profile_dir}/config`, `XDG_DATA_HOME={profile_dir}/data` | `~/.config/opencode`, `~/.local/share/opencode` |

El placeholder `{profile_dir}` se sustituye por la ruta absoluta de la carpeta
del perfil al lanzar.

## Lanzamiento

1. Crear la carpeta del perfil si no existe (`create_dir_all`).
2. Construir prefijo de entorno estilo cmd: `set "K=V" && set "K2=V2" && `.
3. Terminal: preferir Windows Terminal:
   `wt.exe -d "<workdir>" new-tab --title "<App> · <perfil>" cmd /k "<envs> && "<exe>""`
   Si `wt.exe` no existe → fallback `cmd.exe /c start "" cmd /k "<envs> && "<exe>""`.
4. Toda ruta entre comillas dobles.

## Estado de login

`login_check` resuelto: si el archivo existe y no está vacío → "✓ sesión
activa"; si no → "sin iniciar sesión".

## UI (egui)

- Panel izquierdo: árbol App → Perfiles.
- Panel central: perfiles de la app seleccionada, cada uno con badge de estado
  y botones Lanzar / Renombrar / Eliminar.
- Barra superior: Nuevo perfil, Actualizar detección; indicadores de apps
  detectadas/no detectadas.
- Diálogo nuevo perfil: nombre + checkbox "copiar configuración existente".
- Diálogo lanzar: directorio de trabajo (selector nativo con `rfd`), recuerda
  el último usado por perfil.

## Estructura de módulos

```
src/main.rs      — entrada eframe, estado de la app
src/registry.rs  — AppDef, apps built-in, merge de overrides, sustitución de {profile_dir}
src/config.rs    — Config (TOML), carpeta de datos, carga/guardado
src/discovery.rs — detección de exes (PATH + ubicaciones comunes)
src/profiles.rs  — CRUD de perfiles, validación de nombres, estado de login, copiar config
src/launcher.rs  — construcción del comando (wt/cmd) y lanzamiento
src/ui.rs        — pantallas egui
```

## Riesgos / abierto

- Wrappers npm (`.cmd`) vs exes reales: la detección prueba varias extensiones.
- Comandos anidados `cmd /k` con comillas: el plan incluye tests de construcción
  del comando con rutas que contienen espacios.
- OpenCode respeta XDG en Windows según docs; verificar en ejecución real.