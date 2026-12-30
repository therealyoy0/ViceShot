//! As Vodka's `larp_gpu::studio` has it in our build, without its presenter.
use std::any::Any;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

pub enum Turn {
    Nothing,
    Draw { depth: bool },
}

pub trait Studio: Send {
    fn turn(&mut self) -> Turn;
    fn draw(&mut self, scene: &Scene) -> Result<Box<dyn Any + Send>, String>;
    fn rest(&mut self);
}

pub struct Scene<'a> {
    pub device: &'a ID3D12Device,
    pub list: &'a ID3D12GraphicsCommandList,
    pub picture: &'a ID3D12Resource,
    pub view: DXGI_FORMAT,
    pub linear: bool,
    pub target: &'a ID3D12Resource,
    pub format: DXGI_FORMAT,
    pub size: [u32; 2],
    pub white: f32,
    pub depth: Option<&'a Depth>,
    pub mirrors: Option<&'a Mirrors>,
}

pub struct Depth {
    pub texture: ID3D12Resource,
    pub size: [u32; 2],
    pub to_world: [[f64; 4]; 4],
    pub to_clip: [[f64; 4]; 4],
    pub jitter: [f32; 2],
    pub hold: Box<dyn Any + Send>,
}

#[derive(Clone)]
pub struct Mirrors {
    pub size: [u32; 2],
    pub faces: ID3D12Resource,
    pub shine: ID3D12Resource,
    pub paint: ID3D12Resource,
    pub far: ID3D12Resource,
    pub glass: Option<ID3D12Resource>,
}

static INSTALLED: Mutex<Option<Box<dyn Studio>>> = Mutex::new(None);

pub fn install(studio: Box<dyn Studio>) {
    *INSTALLED.lock().unwrap_or_else(PoisonError::into_inner) = Some(studio);
}

/// Whoever is installed, if somebody is.
pub fn with<T>(run: impl FnOnce(&mut dyn Studio) -> T) -> Option<T> {
    INSTALLED.lock().unwrap_or_else(PoisonError::into_inner).as_mut().map(|studio| run(studio.as_mut()))
}
