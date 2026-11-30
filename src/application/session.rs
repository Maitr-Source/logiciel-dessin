//! État du document et commandes de lecture et d'écriture des projets.

use super::{Canvas, DrawingApp, FileDialogKind, Instant};

/// Actions qui détruisent le document courant et nécessitent une confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    NewProject,
    OpenProject,
    ResizeCanvas,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DocumentState {
    revision: u64,
    dimensions: (u32, u32),
    layers: Vec<LayerState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LayerState {
    name: String,
    visible: bool,
    opacity: u32,
    blend_mode: u32,
    clipping: bool,
    has_mask: bool,
}

impl DrawingApp {
    pub(super) fn capture_document_state(canvas: &Canvas) -> DocumentState {
        DocumentState {
            revision: canvas.document_revision(),
            dimensions: (canvas.width, canvas.height),
            layers: canvas
                .layers
                .iter()
                .map(|layer| LayerState {
                    name: layer.name.clone(),
                    visible: layer.visible,
                    opacity: layer.opacity.to_bits(),
                    blend_mode: layer.blend_mode as u32,
                    clipping: layer.clipping,
                    has_mask: layer.mask_cpu.is_some(),
                })
                .collect(),
        }
    }

    /// L'état courant diffère-t-il du dernier enregistrement ?
    pub fn is_dirty(&self) -> bool {
        self.saved_state.as_ref() != Some(&Self::capture_document_state(&self.canvas))
    }

    fn mark_saved(&mut self) {
        self.saved_state = Some(Self::capture_document_state(&self.canvas));
        self.reset_autosave_session();
    }

    pub(super) fn reset_autosave_session(&mut self) {
        self.autosave_session = None;
        self.autosaved_fingerprint = None;
        self.autosave_error = None;
        self.last_autosave = Instant::now();
    }

    pub(super) fn reset_document_session(&mut self, path: Option<std::path::PathBuf>, saved: bool) {
        self.current_project_path = path;
        self.draft_autosave_path = crate::storage::autosave::new_draft_path(&self.profile.autosave);
        self.pending_dabs.clear();
        self.is_drawing = false;
        self.shape_start = None;
        self.shape_current = None;
        self.saved_state = saved.then(|| Self::capture_document_state(&self.canvas));
        self.reset_autosave_session();
    }

    pub fn save_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) {
        let p_ref = path.as_ref();
        let p_display = p_ref.display().to_string();
        let result = self
            .canvas
            .read_project(device, queue)
            .and_then(|project| crate::storage::agd_file::save_to_path(&project, p_ref));
        match result {
            Ok(()) => {
                self.recent_store.add(p_ref);
                if let Err(err) = self.recent_store.save() {
                    crate::error_log::log_error("Projets recents", &err);
                }
                if self.current_project_path.is_none() {
                    self.remove_draft_autosave(p_ref);
                }
                self.current_project_path = Some(p_ref.to_path_buf());
                self.mark_saved();
                self.status_message = Some((
                    format!("Projet enregistré avec succès : {}", p_display),
                    Instant::now(),
                ));
                if let Some(action) = self.save_follow_up.take() {
                    self.execute_pending_action(action, device, queue);
                }
            }
            Err(e) => {
                self.save_follow_up = None;
                self.pending_path = None;
                crate::error_log::log_error("Enregistrement .agd", &e);
                self.status_message = Some((
                    format!("Erreur lors de l'enregistrement .agd : {}", e),
                    Instant::now(),
                ));
            }
        }
    }

    pub fn load_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let path = path.as_ref();
        self.load_document(device, queue, path)?;
        self.reset_document_session(Some(path.to_path_buf()), true);
        self.recent_store.add(path);
        if let Err(err) = self.recent_store.save() {
            crate::error_log::log_error("Projets recents", &err);
        }
        self.status_message = Some((
            format!("Projet chargé avec succès : {}", path.display()),
            Instant::now(),
        ));
        Ok(())
    }

    pub(super) fn load_document(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: &std::path::Path,
    ) -> Result<(), String> {
        if let Err(error) = self.canvas.load_agd(device, queue, path) {
            crate::error_log::log_error("Chargement .agd", &error);
            self.status_message = Some((
                format!("Erreur lors du chargement .agd : {error}"),
                Instant::now(),
            ));
            return Err(error);
        }
        self.show_welcome_screen = false;
        Ok(())
    }

    pub fn request_new_project(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::NewProject, device, queue);
    }

    pub fn request_open_project(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::OpenProject, device, queue);
    }

    pub fn request_resize_canvas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::ResizeCanvas, device, queue);
    }

    pub fn request_quit(&mut self) {
        if self.is_dirty() {
            self.pending_action = Some(PendingAction::Quit);
            self.dirty_confirm_open = true;
        } else {
            self.quit_confirmed = true;
        }
    }

    fn request_action(
        &mut self,
        action: PendingAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if self.is_dirty() {
            self.pending_action = Some(action);
            self.dirty_confirm_open = true;
        } else {
            self.execute_pending_action(action, device, queue);
        }
    }

    pub(super) fn execute_pending_action(
        &mut self,
        action: PendingAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        match action {
            PendingAction::NewProject => self.open_new_project_dialog(),
            PendingAction::OpenProject => {
                if let Some(path) = self.pending_path.take() {
                    let _ = self.load_agd(device, queue, path);
                } else {
                    self.file_dialog.open(
                        FileDialogKind::OpenAgd,
                        self.current_project_path.as_deref(),
                    );
                }
            }
            PendingAction::ResizeCanvas => self.open_resize_canvas_dialog(),
            PendingAction::Quit => self.quit_confirmed = true,
        }
    }
}
