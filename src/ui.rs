use crate::config::{self, Config, Profile};
use crate::discovery;
use crate::launcher;
use crate::profiles;
use crate::registry::{self, AppDef};
use anyhow::bail;
use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;

pub struct AppState {
    pub config: Config,
    pub apps: Vec<AppDef>,
    pub selected_app: Option<String>,
    pub detected: HashMap<String, Option<PathBuf>>,
    pub error: Option<String>,
    // Diálogos
    pub show_new_profile: bool,
    pub new_profile_name: String,
    pub new_profile_copy: bool,
    pub rename_target: Option<(String, String)>,
    pub rename_value: String,
    pub delete_target: Option<(String, String)>,
    pub launch_target: Option<(String, String)>,
    pub launch_workdir: String,
}

impl AppState {
    pub fn new() -> Self {
        Self::for_data_dir(config::data_dir())
    }

    /// Construye el estado para una carpeta de datos concreta (usado en tests).
    pub fn for_data_dir(data_dir: PathBuf) -> Self {
        let config_path = data_dir.join("config.toml");
        let (config, load_error) = match config::load(&config_path) {
            Ok(c) => (c, None),
            Err(e) => (
                Config {
                    data_dir: data_dir.clone(),
                    app_overrides: vec![],
                    profiles: vec![],
                },
                Some(format!(
                    "No se pudo cargar {}: {e:#} — se usarán valores por defecto",
                    config_path.display()
                )),
            ),
        };
        let mut state = Self {
            config,
            apps: Vec::new(),
            selected_app: None,
            detected: HashMap::new(),
            error: load_error,
            show_new_profile: false,
            new_profile_name: String::new(),
            new_profile_copy: false,
            rename_target: None,
            rename_value: String::new(),
            delete_target: None,
            launch_target: None,
            launch_workdir: String::new(),
        };
        state.refresh();
        state
    }

    fn config_path(&self) -> PathBuf {
        self.config.data_dir.join("config.toml")
    }

    fn perfiles_root(&self) -> PathBuf {
        self.config.data_dir.join("perfiles")
    }

    fn app(&self, id: &str) -> Option<&AppDef> {
        self.apps.iter().find(|a| a.id == id)
    }

    pub fn profiles_of(&self, app_id: &str) -> Vec<&Profile> {
        self.config
            .profiles
            .iter()
            .filter(|p| p.app == app_id)
            .collect()
    }

    /// Recarga el registro de apps (built-in + overrides) y re-detecta exes.
    pub fn refresh(&mut self) {
        self.apps =
            registry::apply_overrides(registry::builtin_apps(), self.config.app_overrides.clone());
        self.detected.clear();
        for app in &self.apps {
            self.detected
                .insert(app.id.clone(), discovery::find_exe(&app.exe));
        }
        let selected_gone = self
            .selected_app
            .as_ref()
            .map(|id| !self.apps.iter().any(|a| &a.id == id))
            .unwrap_or(false);
        if selected_gone {
            self.selected_app = None;
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = config::save(&self.config, &self.config_path()) {
            self.error = Some(format!("No se pudo guardar la configuración: {e:#}"));
        }
    }

    pub fn create_profile(&mut self, app_id: &str, name: &str, copy: bool) -> anyhow::Result<()> {
        let dir = profiles::create(&self.perfiles_root(), app_id, name)?;
        if copy && let Some(app) = self.app(app_id) {
            profiles::copy_existing_config(app, &dir)?;
        }
        self.config.profiles.push(Profile {
            app: app_id.to_string(),
            name: name.to_string(),
            last_workdir: None,
        });
        self.save_config();
        Ok(())
    }

    pub fn delete_profile(&mut self, app_id: &str, name: &str) -> anyhow::Result<()> {
        profiles::delete(&self.perfiles_root(), app_id, name)?;
        self.config
            .profiles
            .retain(|p| !(p.app == app_id && p.name == name));
        self.save_config();
        Ok(())
    }

    pub fn rename_profile(&mut self, app_id: &str, old: &str, new: &str) -> anyhow::Result<()> {
        profiles::rename(&self.perfiles_root(), app_id, old, new)?;
        if let Some(p) = self
            .config
            .profiles
            .iter_mut()
            .find(|p| p.app == app_id && p.name == old)
        {
            p.name = new.to_string();
        }
        self.save_config();
        Ok(())
    }

    pub fn is_logged_in(&self, app_id: &str, name: &str) -> bool {
        let Some(app) = self.app(app_id) else {
            return false;
        };
        let dir = config::profile_dir(&self.config.data_dir, app_id, name);
        let check = registry::resolve_path(&app.login_check, &dir);
        profiles::is_logged_in(&check)
    }

    /// Lanza un perfil: arma el plan (wt o directo) y spawns. Recuerda el workdir.
    pub fn launch(&mut self, app_id: &str, name: &str, workdir: &str) -> anyhow::Result<()> {
        let Some(app) = self.app(app_id).cloned() else {
            bail!("app no encontrada: {}", app_id);
        };
        let Some(exe) = self.detected.get(app_id).and_then(|o| o.clone()) else {
            bail!("{} no está instalada o no se detecta", app.name);
        };
        let profile_dir = config::profile_dir(&self.config.data_dir, app_id, name);
        let wd = if workdir.is_empty() {
            self.config
                .profiles
                .iter()
                .find(|p| p.app == app_id && p.name == name)
                .and_then(|p| p.last_workdir.clone())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        } else {
            PathBuf::from(workdir)
        };
        let wt_available = discovery::find_exe("wt").is_some();
        let plan = launcher::build_plan(&app, &exe, &profile_dir, &wd, wt_available);
        launcher::launch(&plan, &profile_dir)?;
        if let Some(p) = self
            .config
            .profiles
            .iter_mut()
            .find(|p| p.app == app_id && p.name == name)
        {
            p.last_workdir = Some(wd);
        }
        self.save_config();
        Ok(())
    }

    fn open_launch_dialog(&mut self, app_id: &str, name: &str) {
        self.launch_workdir = self
            .config
            .profiles
            .iter()
            .find(|p| p.app == app_id && p.name == name)
            .and_then(|p| p.last_workdir.clone())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        self.launch_target = Some((app_id.to_string(), name.to_string()));
    }
}

impl eframe::App for AppState {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.top_bar(ui);
        self.error_banner(ui);
        egui::Panel::left("arbol")
            .default_size(230.0)
            .show(ui, |ui| self.tree(ui));
        egui::CentralPanel::default().show(ui, |ui| self.center(ui));
        self.dialogs(ui);
    }
}

impl AppState {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("barra").show(ui, |ui| {
            ui.horizontal(|ui| {
                let can_new = self.selected_app.is_some();
                if ui
                    .add_enabled(can_new, egui::Button::new("➕ Nuevo perfil"))
                    .clicked()
                {
                    self.new_profile_name.clear();
                    self.new_profile_copy = false;
                    self.show_new_profile = true;
                }
                if ui.button("🔄 Actualizar detección").clicked() {
                    self.refresh();
                }
                ui.separator();
                for app in self.apps.clone() {
                    match self.detected.get(&app.id) {
                        Some(Some(_)) => {
                            ui.colored_label(egui::Color32::DARK_GREEN, format!("{} ✓", app.name));
                        }
                        _ => {
                            ui.colored_label(egui::Color32::GRAY, format!("{} ✗", app.name));
                        }
                    };
                }
            });
        });
    }

    fn error_banner(&mut self, ui: &mut egui::Ui) {
        let Some(err) = self.error.clone() else {
            return;
        };
        egui::Panel::top("error").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::RED, err);
                if ui.button("✕").clicked() {
                    self.error = None;
                }
            });
        });
    }

    fn tree(&mut self, ui: &mut egui::Ui) {
        ui.heading("Apps");
        for app in self.apps.clone() {
            let n = self.profiles_of(&app.id).len();
            let selected = self.selected_app.as_deref() == Some(app.id.as_str());
            let label = format!("{} ({})", app.name, n);
            ui.selectable_value(&mut self.selected_app, Some(app.id.clone()), label);
            if selected {
                let names: Vec<String> = self
                    .profiles_of(&app.id)
                    .iter()
                    .map(|p| p.name.clone())
                    .collect();
                ui.indent(app.id.as_str(), |ui| {
                    for name in names {
                        ui.label(format!("• {}", name));
                    }
                });
            }
        }
    }

    fn center(&mut self, ui: &mut egui::Ui) {
        let Some(app_id) = self.selected_app.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label("Selecciona una app en el panel izquierdo");
            });
            return;
        };
        let Some(app) = self.app(&app_id) else {
            return;
        };
        let app_name = app.name.clone();
        let detected = self.detected.get(&app_id).and_then(|o| o.clone());
        ui.heading(format!("{} — perfiles", app_name));
        if detected.is_none() {
            ui.colored_label(
                egui::Color32::from_rgb(200, 150, 0),
                format!(
                    "{} no se detecta en el sistema. Revisa que esté instalada y pulsa «Actualizar detección».",
                    app_name
                ),
            );
        }
        ui.add_space(8.0);
        let list: Vec<String> = self
            .profiles_of(&app_id)
            .iter()
            .map(|p| p.name.clone())
            .collect();
        if list.is_empty() {
            ui.label("Sin perfiles. Crea uno con «Nuevo perfil».");
        }
        for name in list {
            let logged = self.is_logged_in(&app_id, &name);
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(&name);
                    if logged {
                        ui.colored_label(egui::Color32::DARK_GREEN, "✓ sesión activa");
                    } else {
                        ui.colored_label(egui::Color32::GRAY, "sin iniciar sesión");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(detected.is_some(), egui::Button::new("Lanzar"))
                            .clicked()
                        {
                            self.open_launch_dialog(&app_id, &name);
                        }
                        if ui.button("Renombrar").clicked() {
                            self.rename_target = Some((app_id.clone(), name.clone()));
                            self.rename_value = name.clone();
                        }
                        if ui.button("Eliminar").clicked() {
                            self.delete_target = Some((app_id.clone(), name.clone()));
                        }
                    });
                });
            });
        }
    }

    fn dialogs(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        if self.show_new_profile {
            let mut open = true;
            let selected = self.selected_app.clone();
            egui::Window::new("Nuevo perfil")
                .open(&mut open)
                .show(&ctx, |ui| {
                    if let Some(id) = &selected
                        && let Some(app) = self.app(id)
                    {
                        ui.label(format!("App: {}", app.name));
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_profile_name)
                            .hint_text("nombre del perfil"),
                    );
                    ui.checkbox(&mut self.new_profile_copy, "Copiar configuración existente");
                    ui.horizontal(|ui| {
                        if ui.button("Crear").clicked() {
                            let id = selected.clone().unwrap_or_default();
                            let name = self.new_profile_name.trim().to_string();
                            let copy = self.new_profile_copy;
                            match self.create_profile(&id, &name, copy) {
                                Ok(()) => {
                                    self.new_profile_name.clear();
                                    self.new_profile_copy = false;
                                    self.show_new_profile = false;
                                }
                                Err(e) => self.error = Some(format!("{e:#}")),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            self.show_new_profile = false;
                        }
                    });
                });
            if !open {
                self.show_new_profile = false;
            }
        }

        if let Some((app_id, old)) = self.rename_target.clone() {
            let mut open = true;
            egui::Window::new("Renombrar perfil")
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(format!("De «{}» a:", old));
                    ui.text_edit_singleline(&mut self.rename_value);
                    ui.horizontal(|ui| {
                        if ui.button("Confirmar").clicked() {
                            let new = self.rename_value.trim().to_string();
                            match self.rename_profile(&app_id, &old, &new) {
                                Ok(()) => {
                                    self.rename_target = None;
                                }
                                Err(e) => self.error = Some(format!("{e:#}")),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            self.rename_target = None;
                        }
                    });
                });
            if !open {
                self.rename_target = None;
            }
        }

        if let Some((app_id, name)) = self.delete_target.clone() {
            let mut open = true;
            egui::Window::new("Eliminar perfil")
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(format!(
                        "¿Eliminar el perfil «{}» y sus datos? Esta acción no se puede deshacer.",
                        name
                    ));
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new("Eliminar").fill(egui::Color32::RED))
                            .clicked()
                        {
                            match self.delete_profile(&app_id, &name) {
                                Ok(()) => {
                                    self.delete_target = None;
                                }
                                Err(e) => self.error = Some(format!("{e:#}")),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            self.delete_target = None;
                        }
                    });
                });
            if !open {
                self.delete_target = None;
            }
        }

        if let Some((app_id, name)) = self.launch_target.clone() {
            let mut open = true;
            egui::Window::new(format!("Lanzar «{}»", name))
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label("Directorio de trabajo:");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.launch_workdir);
                        if ui.button("Examinar...").clicked()
                            && let Some(folder) = rfd::FileDialog::new().pick_folder()
                        {
                            self.launch_workdir = folder.to_string_lossy().to_string();
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Lanzar").clicked() {
                            let wd = self.launch_workdir.trim().to_string();
                            match self.launch(&app_id, &name, &wd) {
                                Ok(()) => {
                                    self.launch_target = None;
                                }
                                Err(e) => self.error = Some(format!("{e:#}")),
                            }
                        }
                        if ui.button("Cancelar").clicked() {
                            self.launch_target = None;
                        }
                    });
                });
            if !open {
                self.launch_target = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(tmp: &tempfile::TempDir) -> AppState {
        AppState::for_data_dir(tmp.path().to_path_buf())
    }

    #[test]
    fn create_profile_crea_dir_y_guarda() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        st.create_profile("claude", "trabajo", false).unwrap();
        assert!(
            tmp.path()
                .join("perfiles")
                .join("claude")
                .join("trabajo")
                .is_dir()
        );
        assert_eq!(st.profiles_of("claude").len(), 1);
        let st2 = AppState::for_data_dir(tmp.path().to_path_buf());
        assert_eq!(st2.profiles_of("claude").len(), 1);
    }

    #[test]
    fn create_profile_invalido_no_toca_nada() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        assert!(st.create_profile("claude", "..", false).is_err());
        assert!(st.profiles_of("claude").is_empty());
    }

    #[test]
    fn delete_profile_borra_dir_y_registro() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        st.create_profile("claude", "trabajo", false).unwrap();
        let dir = tmp.path().join("perfiles").join("claude").join("trabajo");
        st.delete_profile("claude", "trabajo").unwrap();
        assert!(!dir.exists());
        assert!(st.profiles_of("claude").is_empty());
        let st2 = AppState::for_data_dir(tmp.path().to_path_buf());
        assert!(st2.profiles_of("claude").is_empty());
    }

    #[test]
    fn rename_profile_actualiza_config() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        st.create_profile("claude", "viejo", false).unwrap();
        st.rename_profile("claude", "viejo", "nuevo").unwrap();
        assert!(
            !tmp.path()
                .join("perfiles")
                .join("claude")
                .join("viejo")
                .exists()
        );
        assert!(
            tmp.path()
                .join("perfiles")
                .join("claude")
                .join("nuevo")
                .is_dir()
        );
        assert_eq!(st.profiles_of("claude")[0].name, "nuevo");
    }

    #[test]
    fn login_status_refleja_credenciales() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        st.create_profile("claude", "trabajo", false).unwrap();
        assert!(!st.is_logged_in("claude", "trabajo"));
        let creds = tmp
            .path()
            .join("perfiles")
            .join("claude")
            .join("trabajo")
            .join(".credentials.json");
        std::fs::write(creds, "{}").unwrap();
        assert!(st.is_logged_in("claude", "trabajo"));
    }

    #[test]
    fn config_corrupta_arranca_con_default_y_error() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("config.toml"), "[invalid").unwrap();
        let st = AppState::for_data_dir(tmp.path().to_path_buf());
        assert!(st.config.profiles.is_empty());
        assert!(st.error.is_some());
    }

    #[test]
    fn refresh_carga_apps_built_in() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = state(&tmp);
        st.refresh();
        let ids: Vec<&str> = st.apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["claude", "codex", "opencode"]);
    }
}
