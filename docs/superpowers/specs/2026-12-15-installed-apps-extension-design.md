# Extensión v1.5 — Apps instaladas del sistema

**Fecha:** 2026-12-15
**Estado:** Opción A aprobada por el usuario ("si") sobre la propuesta presentada en conversación.
**Spec base:** `2026-12-15-dual-apps-manager-design.md`

## Intención

El usuario quiere que el gestor muestre **todas las apps instaladas en su PC** y
marque **cuáles puede duplicar** (inspiración: Dual Apps de Xiaomi, versión
general de escritorio — no solo las 3 CLI).

## Alcance acordado (opción A)

1. **Enumeración** vía registro de Windows: `HKLM\...\Uninstall` (64-bit),
   `HKLM\SOFTWARE\WOW6432Node\...\Uninstall` (32-bit) y `HKCU\...\Uninstall`.
   Se descartan entradas sin `DisplayName`, componentes de sistema
   (`SystemComponent=1`) y duplicados nombre+versión.
2. **Categorías de duplicabilidad:**
   - 🟢 **Duplicable (aislado)** — coincide con una `AppDef` conocida (registro
     TOML extensible; CLI con config aislable).
   - 🔵 **Perfiles nativos** — navegadores Chromium (chrome, msedge, brave,
     opera, vivaldi, chromium): duplicar = lanzar con
     `--user-data-dir <perfil>`. Firefox cae en best-effort (usa
     `%APPDATA%\Mozilla`, la redirección suele funcionar).
   - 🟡 **Best-effort** — el resto con ejecutable localizable: duplicar =
     lanzar con `APPDATA`/`LOCALAPPDATA`/`TEMP`/`TMP` redirigidos a la carpeta
     del perfil. Muchas apps (Electron) aíslan datos; otras comparten config
     del registro o rechazan una segunda instancia. La UI lo advierte.
   - ⚪ **Sin ejecutable** — sin `DisplayIcon`/`InstallLocation` utilizable:
     no duplicable (limitación documentada).
3. **Resolución del exe:** `DisplayIcon` con formato `<ruta>,<índice>` →
   `rsplit_once(',')` si la parte derecha es numérica. Fallback: ningún exe →
   categoría ⚪.
4. **UI:** pestañas "Herramientas CLI" (experiencia actual intacta) y "Apps
   instaladas" (lista con búsqueda, badge de categoría, detalle con versión /
   editor / ruta, y flujo crear perfil → lanzar reutilizando la maquinaria
   existente).
5. **Persistencia:** los perfiles de apps del sistema se guardan igual en
   `datos/config.toml` (`app` = slug único del nombre). Las `AppDef` de apps
   del sistema se generan en runtime desde la enumeración (no se serializan).

## Decisiones técnicas

- Crate `winreg` para el registro (lectura, sin elevación).
- `AppDef` gana `args: Vec<String>` (con sustitución `{profile_dir}`) para
  navegadores; el launcher los incluye en el cmdline de wt y en el spawn de
  fallback (`LaunchPlan.args`).
- Guardas de citación: el cmdline de wt nunca empieza con comilla — si una app
  no tiene variables de entorno, se antepon `set "DUALES_LAUNCH=1" && `.
- `login_check` vacío (apps del sistema) → la UI usa la heurística "la carpeta
  del perfil no está vacía" como señal de "con datos".
- Menú Inicio / apps UWP (.lnk): fuera de v1.5 (solo registro).

## Non-goals (v1.5)

- Sandboxing/inyección de API (enfoque B — garantía real para cualquier app).
- Cuentas de Windows separadas (enfoque C).
- Detección dinámica de "esta app no aísla" (solo heurística estática).
- Iconos de las apps en la UI (texto + badge primero).

## Riesgos

- Apps sin `DisplayIcon` pero duplicables quedan en ⚪ — limitación aceptada y
  documentada.
- Best-effort: el éxito varía por app — es el comportamiento esperado y se
  advierte en la UI.
- `winreg` en claves con valores raros (REG_EXPAND_SZ, tipos mixtos): leer como
  `Result` y descartar valores ilegibles.