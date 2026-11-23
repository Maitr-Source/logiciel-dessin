//! Common test harness modules and headless GPU context
#![allow(dead_code)]

pub mod blend_helper;
pub mod brush_helper;
pub mod color_helper;
pub mod project_helper;
pub mod undo_helper;

use std::sync::OnceLock;
use wgpu::{Device, Queue};

static GPU_CONTEXT: OnceLock<Option<(Device, Queue)>> = OnceLock::new();

/// Provides a headless WGPU Device and Queue for headless GPU rendering tests
pub fn get_headless_gpu() -> Option<(&'static Device, &'static Queue)> {
    GPU_CONTEXT
        .get_or_init(|| {
            let instance = wgpu::Instance::default();
            let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            }))
            .or_else(|_| {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::default(),
                    compatible_surface: None,
                    force_fallback_adapter: true,
                    ..Default::default()
                }))
            })
            .ok()?;

            let (device, queue) = pollster::block_on(adapter.request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("E2E Headless Test Device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::default(),
                    ..Default::default()
                },
            ))
            .ok()?;

            Some((device, queue))
        })
        .as_ref()
        .map(|(d, q)| (d, q))
}
