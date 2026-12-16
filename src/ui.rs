use crate::config::{self, Config, Profile};
use crate::discovery;
use crate::launcher;
use crate::profiles;
use crate::registry::{self, AppDef};
use crate::system::{
    Category, InstalledApp, app_def_for_installed, categorize, enumerate_installed,
};
use anyhow::bail;
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Cli,
    Instaladas,
}

#[derive(Clone)]
pub struct SystemEntry {
    pub app: InstalledApp,
    pub def: Option<AppDef>,
    pub category: Category,
}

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
    // Vista de apps instaladas
    pub view: View,
    pub search: String,
    pub system_apps: Vec<InstalledApp>,
    pub system_entries: Vec<SystemEntry>,
    pub system_scanned: bool,
    pub selected_system: Option<usize>,
    pub new_profile_app: Option<String>,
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
            view: View::default(),
            search: String::new(),
            system_apps: Vec::new(),
            system_entries: Vec::new(),
            system_scanned: false,
            selected_system: None,
            new_profile_app: None,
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

    /// Re-escanea el registro y reconstruye las entradas de apps del sistema.
    pub fn scan_system(&mut self) {
        self.system_apps = enumerate_installed();
        self.build_system_entries();
        self.system_scanned = true;
    }

    fn build_system_entries(&mut self) {
        let apps = self.apps.clone();
        let mut taken: Vec<String> = apps.iter().map(|a| a.id.clone()).collect();
        self.system_entries = self
            .system_apps
            .iter()
            .map(|app| {
                let category = categorize(app, &apps);
                let def = match category {
                    // Sin exe no se puede lanzar; si coincide con una CLI, esa la gestiona.
                    Category::SinEjecutable | Category::Aislado => None,
                    _ => {
                        let d = app_def_for_installed(app, &taken);
                        taken.push(d.id.clone());
                        Some(d)
                    }
                };
                SystemEntry {
                    app: app.clone(),
                    def,
                    category,
                }
            })
            .collect();
        if self
            .selected_system
            .is_some_and(|i| i >= self.system_entries.len())
        {
            self.selected_system = None;
        }
    }

    /// Busca una AppDef por id, sea CLI o del sistema.
    fn find_def(&self, id: &str) -> Option<&AppDef> {
        self.apps
            .iter()
            .chain(self.system_entries.iter().filter_map(|e| e.def.as_ref()))
            .find(|a| a.id == id)
    }

    /// Ruta del ejecutable: directo si el exe es absoluto y existe; si no, discovery.
    fn exe_for(&self, def: &AppDef) -> Option<PathBuf> {
        self.exe_for_with(def, discovery::find_exe)
    }

    fn exe_for_with(
        &self,
        def: &AppDef,
        finder: impl Fn(&str) -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        let direct = PathBuf::from(&def.exe);
        if direct.is_absolute() && direct.is_file() {
            Some(direct)
        } else {
            finder(&def.exe)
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
        let Some(app) = self.find_def(app_id) else {
            return false;
        };
        let dir = config::profile_dir(&self.config.data_dir, app_id, name);
        if app.login_check.is_empty() {
            // Apps del sistema: heurística "la carpeta del perfil no está vacía".
            return std::fs::read_dir(&dir)
                .map(|mut d| d.next().is_some())
                .unwrap_or(false);
        }
        let check = registry::resolve_path(&app.login_check, &dir);
        profiles::is_logged_in(&check)
    }

    /// Lanza un perfil: arma el plan (wt o directo) y spawns. Recuerda el workdir.
    pub fn launch(&mut self, app_id: &str, name: &str, workdir: &str) -> anyhow::Result<()> {
        let Some(app) = self.find_def(app_id).cloned() else {
            bail!("app no encontrada: {}", app_id);
        };
        let Some(exe) = self.exe_for(&app) else {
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
        if self.view == View::Cli {
            egui::Panel::left("arbol")
                .default_size(230.0)
                .show(ui, |ui| self.tree(ui));
            egui::CentralPanel::default().show(ui, |ui| self.center(ui));
        } else {
            if !self.system_scanned {
                self.scan_system();
            }
            egui::Panel::left("sistema")
                .default_size(280.0)
                .show(ui, |ui| self.system_list(ui));
            egui::CentralPanel::default().show(ui, |ui| self.system_details(ui));
        }
        self.dialogs(ui);
    }
}

impl AppState {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("barra").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.view, View::Cli, "Herramientas CLI");
                ui.selectable_value(&mut self.view, View::Instaladas, "Apps instaladas");
                ui.separator();
                if self.view == View::Cli {
                    let can_new = self.selected_app.is_some();
                    if ui
                        .add_enabled(can_new, egui::Button::new("➕ Nuevo perfil"))
                        .clicked()
                    {
                        self.new_profile_app = self.selected_app.clone();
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
                                ui.colored_label(
                                    egui::Color32::DARK_GREEN,
                                    format!("{} ✓", app.name),
                                );
                            }
                            _ => {
                                ui.colored_label(egui::Color32::GRAY, format!("{} ✗", app.name));
                            }
                        };
                    }
                } else {
                    if ui.button("🔄 Re-escanear").clicked() {
                        self.scan_system();
                    }
                    ui.label(format!("{} apps instaladas", self.system_entries.len()));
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
            self.render_profile_row(ui, &app_id, &name, detected.is_some());
        }
    }

    fn render_profile_row(
        &mut self,
        ui: &mut egui::Ui,
        app_id: &str,
        name: &str,
        can_launch: bool,
    ) {
        let logged = self.is_logged_in(app_id, name);
        let system_style = self
            .find_def(app_id)
            .map(|d| d.login_check.is_empty())
            .unwrap_or(false);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.strong(name);
                if logged {
                    let text = if system_style {
                        "✓ con datos"
                    } else {
                        "✓ sesión activa"
                    };
                    ui.colored_label(egui::Color32::DARK_GREEN, text);
                } else {
                    let text = if system_style {
                        "perfil vacío"
                    } else {
                        "sin iniciar sesión"
                    };
                    ui.colored_label(egui::Color32::GRAY, text);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(can_launch, egui::Button::new("Lanzar"))
                        .clicked()
                    {
                        self.open_launch_dialog(app_id, name);
                    }
                    if ui.button("Renombrar").clicked() {
                        self.rename_target = Some((app_id.to_string(), name.to_string()));
                        self.rename_value = name.to_string();
                    }
                    if ui.button("Eliminar").clicked() {
                        self.delete_target = Some((app_id.to_string(), name.to_string()));
                    }
                });
            });
        });
    }

    fn system_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("🔍");
            ui.text_edit_singleline(&mut self.search);
        });
        let query = self.search.to_lowercase();
        let indices: Vec<usize> = self
            .system_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| query.is_empty() || e.app.name.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        ui.label(format!(
            "{} de {} apps",
            indices.len(),
            self.system_entries.len()
        ));
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for i in indices {
                let (emoji, _) = category_visual(self.system_entries[i].category);
                let name = self.system_entries[i].app.name.clone();
                ui.selectable_value(
                    &mut self.selected_system,
                    Some(i),
                    format!("{} {}", emoji, name),
                );
            }
        });
    }

    fn system_details(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.selected_system else {
            ui.centered_and_justified(|ui| {
                ui.label("Selecciona una app instalada");
            });
            return;
        };
        let Some(entry) = self.system_entries.get(i).cloned() else {
            return;
        };
        let (emoji, color) = category_visual(entry.category);
        ui.heading(&entry.app.name);
        ui.colored_label(
            color,
            format!("{} {}", emoji, category_name(entry.category)),
        );
        let names: Vec<String> = match &entry.def {
            Some(def) => self
                .profiles_of(&def.id)
                .iter()
                .map(|p| p.name.clone())
                .collect(),
            None => vec![],
        };
        let can_launch = entry
            .def
            .as_ref()
            .map(|d| Path::new(&d.exe).is_file())
            .unwrap_or(false);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(v) = &entry.app.version {
                ui.label(format!("Versión: {v}"));
            }
            if let Some(p) = &entry.app.publisher {
                ui.label(format!("Editor: {p}"));
            }
            if let Some(exe) = &entry.app.exe {
                ui.label(format!("Ejecutable: {}", exe.display()));
            }
            ui.add_space(4.0);
            match entry.category {
                Category::SinEjecutable => {
                    ui.colored_label(
                        egui::Color32::GRAY,
                        "No duplicable: sin ejecutable localizable (el registro solo apunta a un icono del sistema).",
                    );
                }
                Category::Aislado => {
                    ui.label("Esta app coincide con una herramienta conocida: se gestiona en «Herramientas CLI».");
                }
                Category::PerfilesNativos => {
                    ui.label("Duplicación con perfil nativo del navegador (--user-data-dir): datos y sesión 100% aislados.");
                }
                Category::BestEffort => {
                    ui.colored_label(
                        egui::Color32::from_rgb(200, 150, 0),
                        "Duplicación best-effort: APPDATA/LOCALAPPDATA/TEMP se redirigen al perfil. Muchas apps aíslan sus datos; algunas pueden compartir configuración del registro o rechazar una segunda instancia.",
                    );
                }
            }
            if let Some(def) = &entry.def {
                ui.add_space(8.0);
                if ui.button("➕ Nuevo perfil").clicked() {
                    self.new_profile_app = Some(def.id.clone());
                    self.new_profile_name.clear();
                    self.new_profile_copy = false;
                    self.show_new_profile = true;
                }
                if names.is_empty() {
                    ui.label("Sin perfiles todavía.");
                }
                for name in names {
                    self.render_profile_row(ui, &def.id, &name, can_launch);
                }
            }
        });
    }

    fn dialogs(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        if self.show_new_profile {
            let mut open = true;
            let selected = self.new_profile_app.clone();
            egui::Window::new("Nuevo perfil")
                .open(&mut open)
                .show(&ctx, |ui| {
                    if let Some(id) = &selected
                        && let Some(app) = self.find_def(id)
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

fn category_visual(cat: Category) -> (&'static str, egui::Color32) {
    match cat {
        Category::Aislado => ("🟢", egui::Color32::DARK_GREEN),
        Category::PerfilesNativos => ("🔵", egui::Color32::BLUE),
        Category::BestEffort => ("🟡", egui::Color32::from_rgb(200, 150, 0)),
        Category::SinEjecutable => ("⚪", egui::Color32::GRAY),
    }
}

fn category_name(cat: Category) -> &'static str {
    match cat {
        Category::Aislado => "Duplicable (aislado)",
        Category::PerfilesNativos => "Perfiles nativos",
        Category::BestEffort => "Best-effort",
        Category::SinEjecutable => "Sin ejecutable",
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
    fn exe_for_directo_y_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let real_exe = tmp.path().join("fake.exe");
        std::fs::write(&real_exe, "").unwrap();
        let st = AppState::for_data_dir(tmp.path().to_path_buf());
        let mut def = st.apps[0].clone();
        // exe absoluto existente → directo, sin discovery
        def.exe = real_exe.to_string_lossy().to_string();
        assert_eq!(st.exe_for(&def), Some(real_exe.clone()));
        // exe no absoluto → el finder recibe el nombre
        def.exe = "fake-nombre".to_string();
        let found = st.exe_for_with(&def, |name| {
            assert_eq!(name, "fake-nombre");
            Some(PathBuf::from(r"C:\encontrado\fake-nombre.exe"))
        });
        assert_eq!(found, Some(PathBuf::from(r"C:\encontrado\fake-nombre.exe")));
        // absoluto inexistente → cae al finder (que devuelve None)
        def.exe = tmp
            .path()
            .join("no-existe.exe")
            .to_string_lossy()
            .to_string();
        assert_eq!(st.exe_for_with(&def, |_| None), None);
    }

    #[test]
    fn login_status_app_sistema_por_carpeta() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = AppState::for_data_dir(tmp.path().to_path_buf());
        st.system_entries.push(SystemEntry {
            app: InstalledApp {
                name: "SysApp".to_string(),
                version: None,
                publisher: None,
                exe: Some(PathBuf::from(r"C:\x\sysapp.exe")),
            },
            def: Some(AppDef {
                id: "sysapp".to_string(),
                name: "SysApp".to_string(),
                exe: r"C:\x\sysapp.exe".to_string(),
                env: Default::default(),
                args: vec![],
                login_check: String::new(),
                copy_from: vec![],
            }),
            category: Category::BestEffort,
        });
        let dir = tmp.path().join("perfiles").join("sysapp").join("p1");
        std::fs::create_dir_all(&dir).unwrap();
        // carpeta vacía → sin datos
        assert!(!st.is_logged_in("sysapp", "p1"));
        std::fs::write(dir.join("algo.txt"), "x").unwrap();
        // carpeta con contenido → con datos
        assert!(st.is_logged_in("sysapp", "p1"));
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
