//! Collecte incrémentale des calques et récupération au démarrage.

use super::{DrawingApp, Instant};
use crate::storage::{agd_file::prepare_project, replace::PreparedFile};
use std::sync::mpsc::{self, TryRecvError};

pub(super) type AutosaveWrite = mpsc::Receiver<Result<PreparedFile, String>>;

/// Signature légère du document, comparée à chaque frame pendant un autosave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveFingerprint {
    document: super::DocumentState,
    pub pending_dabs: usize,
    pub stroke_active: bool,
    pub project_path: Option<std::path::PathBuf>,
}

/// Phases de la machine à états d'autosave, étalée sur plusieurs frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosavePhase {
    Idle,
    /// Une couche est lue par frame ; le numéro est l'index de cette couche.
    ReadingLayer(usize),
    /// Préparation sur un fil de travail, puis publication atomique.
    Writing,
    Completed,
    Failed,
}

/// Machine à états pure (sans GPU), testable indépendamment de la trame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveState {
    pub phase: AutosavePhase,
    pub layer_count: usize,
    pub next_layer: usize,
}

impl AutosaveState {
    pub fn idle() -> Self {
        Self {
            phase: AutosavePhase::Idle,
            layer_count: 0,
            next_layer: 0,
        }
    }

    pub fn start(layer_count: usize) -> Self {
        Self {
            phase: if layer_count == 0 {
                AutosavePhase::Writing
            } else {
                AutosavePhase::ReadingLayer(0)
            },
            layer_count,
            next_layer: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            AutosavePhase::ReadingLayer(_) | AutosavePhase::Writing
        )
    }

    /// Index de la couche à traiter sur cette frame, s'il y en a une.
    pub fn current_layer(&self) -> Option<usize> {
        match self.phase {
            AutosavePhase::ReadingLayer(index) => Some(index),
            _ => None,
        }
    }

    /// Passe à la couche suivante, ou à l'écriture lorsque tout est collecté.
    pub fn layer_committed(&mut self) {
        self.next_layer = self.next_layer.saturating_add(1);
        self.phase = if self.next_layer < self.layer_count {
            AutosavePhase::ReadingLayer(self.next_layer)
        } else {
            AutosavePhase::Writing
        };
    }

    /// Annule immédiatement la session (document modifié pendant la lecture).
    pub fn cancel(&mut self) {
        *self = Self::idle();
    }

    pub fn finish(&mut self) {
        self.phase = AutosavePhase::Completed;
    }

    pub fn fail(&mut self) {
        self.phase = AutosavePhase::Failed;
    }
}

/// Session d'autosave en cours : une seule couche est dupliquée à la fois.
#[derive(Debug)]
pub struct AutosaveSession {
    pub state: AutosaveState,
    pub fingerprint: AutosaveFingerprint,
    pub target: std::path::PathBuf,
    pub project: crate::drawing::document::AgdProject,
    pub read: Option<crate::engine::LayerReadback>,
}

/// Candidat de récupération détecté au démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveCandidate {
    pub autosave_path: std::path::PathBuf,
    pub project_path: Option<std::path::PathBuf>,
}

impl DrawingApp {
    /// Signature du document utilisée pour invalider un autosave en cours.
    pub fn autosave_fingerprint(&self) -> AutosaveFingerprint {
        AutosaveFingerprint {
            document: Self::capture_document_state(&self.canvas),
            pending_dabs: self.pending_dabs.len(),
            stroke_active: self.canvas.is_stroke_active,
            project_path: self.current_project_path.clone(),
        }
    }

    /// Échéance de la prochaine sauvegarde, sans réveil pour un document stable.
    pub fn autosave_due_at(&self) -> Option<Instant> {
        if self.recovery_candidate.is_some()
            || self.is_drawing
            || self.canvas.is_stroke_active
            || !self.pending_dabs.is_empty()
        {
            return None;
        }
        let fingerprint = self.autosave_fingerprint();
        (self.saved_state.as_ref() != Some(&fingerprint.document)
            && self.autosaved_fingerprint.as_ref() != Some(&fingerprint))
        .then(|| self.last_autosave + self.autosave_interval)
    }

    pub fn autosave_in_progress(&self) -> bool {
        self.autosave_session.is_some() || self.autosave_write.is_some()
    }

    /// Avance la machine à états d'autosave d'une seule frame.
    ///
    /// Au plus une couche est lue par frame, avec un sondage GPU non bloquant ;
    /// la compression et l'écriture du temporaire tournent hors de la trame.
    pub fn tick_autosave(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        // Un travail invalidé doit être vidé avant de lancer un autre écrivain.
        if self.autosave_session.is_none()
            && let Some(write) = &self.autosave_write
        {
            if matches!(write.try_recv(), Err(TryRecvError::Empty)) {
                return;
            }
            self.autosave_write = None;
        }

        // Chemin chaud : la signature du document clone le nom de chaque calque
        // et le chemin du projet. Avec un intervalle de 2 s, plus de 99 % des
        // frames n'ont rien à faire : on teste d'abord les conditions bon marché.
        let session_active = self.autosave_session.is_some();
        if !session_active
            && (self.recovery_candidate.is_some()
                || self.last_autosave.elapsed() < self.autosave_interval)
        {
            return;
        }

        let fingerprint = self.autosave_fingerprint();
        if session_active {
            self.resume_autosave(device, queue, fingerprint);
            return;
        }
        if self.is_drawing
            || fingerprint.stroke_active
            || fingerprint.pending_dabs != 0
            || self.saved_state.as_ref() == Some(&fingerprint.document)
            || self.autosaved_fingerprint.as_ref() == Some(&fingerprint)
        {
            return;
        }
        self.start_autosave(device, queue, fingerprint);
    }

    fn start_autosave(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fingerprint: AutosaveFingerprint,
    ) {
        let target = crate::storage::autosave::autosave_path_with_default(
            self.current_project_path.as_deref(),
            &self.draft_autosave_path,
        );
        let state = AutosaveState::start(self.canvas.layers.len());
        let mut read = None;
        if let Some(index) = state.current_layer() {
            match self.canvas.begin_autosave_layer_read(device, queue, index) {
                Ok(handle) => read = Some(handle),
                Err(err) => {
                    self.set_autosave_error(err);
                    self.last_autosave = Instant::now();
                    return;
                }
            }
        }
        let project_data = crate::drawing::document::AgdProject {
            width: self.canvas.width,
            height: self.canvas.height,
            layers: Vec::with_capacity(self.canvas.layers.len()),
        };
        self.autosave_session = Some(AutosaveSession {
            state,
            fingerprint,
            target,
            project: project_data,
            read,
        });
    }

    fn resume_autosave(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fingerprint: AutosaveFingerprint,
    ) {
        let Some(mut session) = self.autosave_session.take() else {
            return;
        };
        let target = crate::storage::autosave::autosave_path_with_default(
            self.current_project_path.as_deref(),
            &self.draft_autosave_path,
        );
        if session.fingerprint != fingerprint || session.target != target {
            session.state.cancel();
            self.set_autosave_error(
                "Autosave annule : le document a change pendant la sauvegarde".to_string(),
            );
            self.last_autosave = Instant::now();
            return;
        }

        match session.state.phase {
            AutosavePhase::ReadingLayer(index) => {
                if session.read.is_none() {
                    match self.canvas.begin_autosave_layer_read(device, queue, index) {
                        Ok(handle) => session.read = Some(handle),
                        Err(err) => {
                            self.set_autosave_error(err);
                            self.last_autosave = Instant::now();
                            return;
                        }
                    }
                }
                let status = match session.read.as_mut() {
                    Some(read) => read.poll(device),
                    None => crate::engine::LayerReadStatus::Failed("Lecture absente".to_string()),
                };
                match status {
                    crate::engine::LayerReadStatus::Pending => {
                        self.autosave_session = Some(session);
                    }
                    crate::engine::LayerReadStatus::Ready(layer) => {
                        session.read = None;
                        session.project.layers.push(layer);
                        session.state.layer_committed();
                        self.autosave_session = Some(session);
                    }
                    crate::engine::LayerReadStatus::Failed(err) => {
                        session.state.fail();
                        self.set_autosave_error(err);
                        self.last_autosave = Instant::now();
                    }
                }
            }
            AutosavePhase::Writing => {
                let result = if let Some(write) = &self.autosave_write {
                    match write.try_recv() {
                        Ok(result) => result.and_then(PreparedFile::publish),
                        Err(TryRecvError::Empty) => {
                            self.autosave_session = Some(session);
                            return;
                        }
                        Err(TryRecvError::Disconnected) => {
                            Err("Le fil d'autosauvegarde s'est arrêté".into())
                        }
                    }
                } else {
                    let (send, receive) = mpsc::channel();
                    let mut project = crate::drawing::document::AgdProject {
                        width: session.project.width,
                        height: session.project.height,
                        layers: Vec::new(),
                    };
                    std::mem::swap(&mut project, &mut session.project);
                    let target = session.target.clone();
                    match std::thread::Builder::new()
                        .name("autosave".into())
                        .spawn(move || {
                            let _ = send.send(prepare_project(&project, &target));
                        }) {
                        Ok(_) => {
                            self.autosave_write = Some(receive);
                            self.autosave_session = Some(session);
                            return;
                        }
                        Err(error) => Err(format!("Démarrage de l'autosauvegarde : {error}")),
                    }
                };
                self.autosave_write = None;
                match result {
                    Ok(()) => {
                        session.state.finish();
                        self.autosaved_fingerprint = Some(session.fingerprint.clone());
                        self.autosave_error = None;
                        self.last_autosave = Instant::now();
                    }
                    Err(err) => {
                        session.state.fail();
                        self.set_autosave_error(err);
                        self.last_autosave = Instant::now();
                    }
                }
            }
            _ => {
                session.state.cancel();
            }
        }
    }

    /// Accepte la récupération de l'autosave détecté au démarrage.
    pub fn accept_recovery(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if let Some(candidate) = self.recovery_candidate.take() {
            let storage = &self.profile.autosave;
            if let Some(path) = &candidate.project_path
                && crate::storage::autosave::autosave_path_with_default(Some(path), storage)
                    != candidate.autosave_path
            {
                let error = "Sauvegarde de secours mal associée".to_string();
                self.status_message = Some((error.clone(), Instant::now()));
                self.recovery_error = Some(error);
                self.recovery_candidate = Some(candidate);
                return;
            }
            if let Err(error) = self.load_document(device, queue, &candidate.autosave_path) {
                self.recovery_error = Some(format!("Récupération impossible : {error}"));
                self.recovery_candidate = Some(candidate);
                return;
            }
            self.recovery_error = None;
            self.reset_document_session(candidate.project_path, false);
            if crate::storage::autosave::is_draft_path(
                &candidate.autosave_path,
                &self.profile.autosave,
            ) {
                self.draft_autosave_path = candidate.autosave_path;
            }
            self.autosaved_fingerprint = Some(self.autosave_fingerprint());
            self.status_message = Some((
                "Autosave récupéré - enregistrez-le pour le conserver".to_string(),
                Instant::now(),
            ));
        }
    }

    pub(super) fn remove_draft_autosave(&self, destination: &std::path::Path) {
        let draft = &self.draft_autosave_path;
        if let Ok(draft_canonical) = draft.canonicalize()
            && destination.canonicalize().ok().as_ref() != Some(&draft_canonical)
            && let Err(error) = std::fs::remove_file(draft)
        {
            crate::error_log::log_error("Suppression du brouillon enregistré", &error.to_string());
        }
    }

    pub fn dismiss_recovery(&mut self) {
        self.recovery_candidate = None;
        self.recovery_error = None;
    }

    /// Consigne une erreur d'autosave dans le HUD et dans le journal disque.
    fn set_autosave_error(&mut self, error: String) {
        crate::error_log::log("ERREUR", &format!("Autosave : {}", error));
        self.autosave_error = Some(error);
    }
}
