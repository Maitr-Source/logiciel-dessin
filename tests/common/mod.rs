//! Contexte GPU headless et profil jetable des suites d'intégration.
#![allow(dead_code)]

use logiciel_dessin::app::DrawingApp;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use wgpu::{Device, Queue};

static GPU_CONTEXT: OnceLock<Result<(Device, Queue, wgpu::AdapterInfo), String>> = OnceLock::new();

pub fn require_headless_gpu() -> (&'static Device, &'static Queue) {
    let (device, queue, info) = GPU_CONTEXT
        .get_or_init(|| {
            let instance = wgpu::Instance::default();
            let mut errors = Vec::new();
            for force_fallback_adapter in [false, true] {
                let options = wgpu::RequestAdapterOptions {
                    force_fallback_adapter,
                    ..Default::default()
                };
                match pollster::block_on(instance.request_adapter(&options)) {
                    Ok(adapter) => {
                        let info = adapter.get_info();
                        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                            label: Some("Headless Test Device"),
                            ..Default::default()
                        })) {
                            Ok((device, queue)) => return Ok((device, queue, info)),
                            Err(error) => {
                                errors.push(format!("périphérique {} : {error}", info.name))
                            }
                        }
                    }
                    Err(error) => errors.push(format!(
                        "adaptateur (fallback={force_fallback_adapter}) : {error}"
                    )),
                }
            }
            Err(errors.join(" | "))
        })
        .as_ref()
        .unwrap_or_else(|error| panic!("GPU headless indisponible : {error}"));

    eprintln!(
        "GPU headless : {} ({:?}, {:?})",
        info.name, info.backend, info.device_type
    );
    (device, queue)
}

pub struct TempProfile(PathBuf);

impl TempProfile {
    pub fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("logiciel-dessin-test-{}-{id}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("Création du profil temporaire {} : {err}", path.display()),
            }
        }
    }
}

impl Drop for TempProfile {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!(
                "Nettoyage du profil temporaire {} : {error}",
                self.0.display()
            );
        }
    }
}

pub fn app_with_temp_profile(
    device: &Device,
    queue: &Queue,
    width: u32,
    height: u32,
) -> (TempProfile, DrawingApp) {
    let profile = TempProfile::new();
    let app = DrawingApp::new_with_profile(device, queue, width, height, &profile.0);
    (profile, app)
}
