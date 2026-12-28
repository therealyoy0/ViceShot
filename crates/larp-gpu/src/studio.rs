//! The photo studio's own settings in the picture (`larp-studio`): before frame generation, frame warp and separate UI planes, as
//! [`crate::color_filter`].
//!
//! What is drawn is not known here: whoever is [`install`]ed says at each present whether there is anything ([`Studio::turn`]), and draws it.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::dlss::nr;
use crate::host::{Host, HostList, transition};
use crate::resource::HostTexture;

/// What a present has to do for the studio.
pub enum Turn {
    Nothing,
    /// `depth`: also how far away everything is ([`Scene::depth`]), where the title says it.
    Draw { depth: bool },
}

pub trait Studio: Send {
    /// Once for each present, before anything of it is drawn.
    fn turn(&mut self) -> Turn;
    /// Records what makes `scene.target` out of `scene.picture`. What comes back is kept until the list has run.
    fn draw(&mut self, scene: &Scene) -> Result<Box<dyn Any + Send>, String>;
    /// There is nothing to draw any more, and the card is through with everything that was: what it took can go.
    fn rest(&mut self);
}

/// A frame's picture, and where it goes.
pub struct Scene<'a> {
    pub device: &'a ID3D12Device,
    /// Open. Whatever it has set may be changed.
    pub list: &'a ID3D12GraphicsCommandList,
    /// Without the interface, if that has a plane of its own. A pixel shader may read it, through a view of the format `view`.
    pub picture: &'a ID3D12Resource,
    pub view: DXGI_FORMAT,
    /// That view decodes sRGB.
    pub linear: bool,
    /// Drawn into, all of it. Its values are encoded: sRGB, or on a screen in HDR PQ and BT.2020.
    pub target: &'a ID3D12Resource,
    pub format: DXGI_FORMAT,
    pub size: [u32; 2],
    /// On a screen in HDR: how bright white is, in nits. Else nought.
    pub white: f32,
    pub depth: Option<&'a Depth>,
    pub mirrors: Option<&'a Mirrors>,
}

/// The depth the title gave the upscaler for this frame. It is in [`D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE`], and has to be left so.
pub struct Depth {
    pub texture: ID3D12Resource,
    /// The part of it the frame uses.
    pub size: [u32; 2],
    /// Camera space to the world, and to clip space. Vectors are rows, and a matrix stands to their right.
    pub to_world: [[f64; 4]; 4],
    pub to_clip: [[f64; 4]; 4],
    /// Off its place by so many of its texels, as the upscaler wants it: what the picture shows at `uv` is at `uv * size + jitter`.
    pub jitter: [f32; 2],
    /// Keeps the texture as it is.
    pub hold: Box<dyn Any + Send>,
}

/// What Ray Reconstruction knew of what mirrors in this frame. All of them are in [`D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE`], and have to be left so.
/// Whoever draws with them keeps them until the list has run.
#[derive(Clone)]
pub struct Mirrors {
    pub size: [u32; 2],
    /// Which way everything faces, in the world, and how rough it is.
    pub faces: ID3D12Resource,
    /// How much of the light it mirrors, and the colour it has without.
    pub shine: ID3D12Resource,
    pub paint: ID3D12Resource,
    /// How far what it mirrors is from there. 65504 is the sky, nought is not known.
    pub far: ID3D12Resource,
    /// The depth with the glass that is before the rest, whose own the others are there.
    pub glass: Option<ID3D12Resource>,
}

static INSTALLED: Mutex<Option<Box<dyn Studio>>> = Mutex::new(None);
static THERE: AtomicBool = AtomicBool::new(false);
static WANTS_DEPTH: AtomicBool = AtomicBool::new(false);
static SAID: AtomicBool = AtomicBool::new(false);

pub fn install(studio: Box<dyn Studio>) {
    *INSTALLED.lock().unwrap_or_else(PoisonError::into_inner) = Some(studio);
    THERE.store(true, Ordering::Release);
}

/// Whether the title's depth is to be kept for a present's use.
pub(crate) fn wants_depth() -> bool {
    WANTS_DEPTH.load(Ordering::Relaxed)
}

fn unavailable(reason: impl std::fmt::Display) {
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(%reason, "photo studio: showing the unmodified picture");
    }
}

/// Owned by the presenter. Each list keeps what it reads until its fence passes.
#[derive(Default)]
pub(crate) struct Stage {
    draws: bool,
    depth: Option<Depth>,
    mirrors: Option<Mirrors>,
    output: Option<Arc<HostTexture>>,
    fence: Option<ID3D12Fence>,
    sent: u64,
    lists: Vec<(HostList, u64)>,
}

impl Stage {
    pub(crate) fn resize(&mut self) {
        self.output = None;
    }

    /// At the beginning of a present, before anybody else takes the frame's depth.
    pub(crate) fn begin(&mut self) {
        (self.draws, self.depth, self.mirrors) = (false, None, None);
        if !THERE.load(Ordering::Acquire) {
            return;
        }
        let mut installed = INSTALLED.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(studio) = installed.as_mut() else { return };
        let depth = match studio.turn() {
            Turn::Nothing => false,
            Turn::Draw { depth } => {
                self.draws = true;
                depth
            }
        };
        let before = WANTS_DEPTH.swap(depth, Ordering::Relaxed);
        if depth {
            self.depth = crate::dlssfg::peek_for_studio();
            self.mirrors = self.depth.as_ref().and_then(|depth| crate::rr::for_studio(depth.size));
        } else if before {
            crate::dlssfg::release_nr_inputs();
        }
    }

    pub(crate) fn present(
        &mut self,
        host: &Host,
        scene: &HostTexture,
        size: [u32; 2],
        format: DXGI_FORMAT,
    ) -> Option<Arc<HostTexture>> {
        let (depth, mirrors) = (self.depth.take(), self.mirrors.take());
        if self.fence.is_none() {
            if !self.draws {
                return None;
            }
            // SAFETY: a fence for our own lists on the graphics queue.
            match unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) } {
                Ok(fence) => self.fence = Some(fence),
                Err(error) => {
                    unavailable(error);
                    return None;
                }
            }
        }
        let fence = self.fence.as_ref()?;
        // SAFETY: our fence, signalled only after each draw.
        let finished = unsafe { fence.GetCompletedValue() };
        if finished == u64::MAX {
            crate::host::fail(format_args!(
                "photo studio: device removed while checking the submission fence"
            ));
        }
        // Release every completed recording, even when a shallower queue
        // means some slots will never be chosen again.
        for (work, sent) in &mut self.lists {
            if *sent != 0 && *sent <= finished {
                work.release();
                *sent = 0;
            }
        }
        if !self.draws {
            if finished >= self.sent {
                *self = Self::default();
                if let Some(studio) = INSTALLED.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
                    studio.rest();
                }
            }
            return None;
        }
        // SAFETY: the scene belongs to this present. Reject invalid inputs
        // before allocating a command list or creating any resource views.
        let desc = unsafe { scene.texture.GetDesc() };
        let hdr = crate::hdr::hdr_active();
        let Some(kind) =
            nr::picture(desc.Format, hdr).filter(|p| nr::valid_surface(&desc, size, format, *p))
        else {
            self.output = None;
            unavailable("unsupported scene format or dimensions");
            return None;
        };
        let index = match self.lists.iter().position(|(_, sent)| *sent == 0) {
            Some(index) => index,
            None => match host.new_closed_list_for(false) {
                Ok(work) => {
                    self.lists.push((work, 0));
                    self.lists.len() - 1
                }
                Err(error) => {
                    unavailable(error);
                    return None;
                }
            },
        };
        let (work, sent) = &mut self.lists[index];
        let target = match record(host, work, scene, size, format, kind, hdr, &mut self.output, depth, mirrors) {
            Ok(target) => target,
            Err(reason) => {
                unavailable(reason);
                return None;
            }
        };
        // Like NR, read after the title's compute work and before it reuses the picture.
        if let Err(error) = host.run_own_over_picture(&work.list, fence, self.sent + 1) {
            crate::host::fail(format_args!(
                "photo studio: a submitted list could not be tracked ({error})"
            ));
        }
        self.sent += 1;
        *sent = self.sent;
        SAID.store(false, Ordering::Relaxed);
        Some(target)
    }
}

fn record(
    host: &Host,
    work: &HostList,
    scene: &HostTexture,
    size: [u32; 2],
    format: DXGI_FORMAT,
    kind: nr::Picture,
    hdr: bool,
    output: &mut Option<Arc<HostTexture>>,
    depth: Option<Depth>,
    mirrors: Option<Mirrors>,
) -> Result<Arc<HostTexture>, String> {
    let target = match output {
        Some(target) => target.clone(),
        None => {
            let common = D3D12_RESOURCE_STATE_COMMON;
            let made = nr::texture(host, size, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, common)?;
            output.insert(Arc::new(HostTexture::own(made, common.0 as u32))).clone()
        }
    };
    let list = &work.list;
    let (read, unread) = crate::barriers::bracket(scene, crate::barriers::ACCESS_SHADER_RESOURCE);
    let common = D3D12_RESOURCE_STATE_COMMON;
    let render = D3D12_RESOURCE_STATE_RENDER_TARGET;
    if work.released() {
        work.open();
    } else {
        work.reset();
    }
    work.note_gpu_work();
    crate::barriers::record_textures(list, &read);
    // SAFETY: our private render target rests in COMMON between uses. The
    // presenter submits all its readers before the next draw on this queue.
    unsafe { list.ResourceBarrier(&[transition(&target.texture, common, render)]) };
    let drawn = {
        let scene = Scene {
            device: &host.device,
            list,
            picture: &scene.texture,
            view: kind.view,
            linear: kind.srgb_view,
            target: &target.texture,
            format,
            size,
            white: if hdr { crate::hdr::scene_paper_white() } else { 0.0 },
            depth: depth.as_ref(),
            mirrors: mirrors.as_ref(),
        };
        match INSTALLED.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            Some(studio) => studio.draw(&scene),
            None => Err("nobody draws".into()),
        }
    };
    // SAFETY: the list is still open and whoever drew left the target in RENDER_TARGET.
    unsafe { list.ResourceBarrier(&[transition(&target.texture, render, common)]) };
    crate::barriers::record_textures(list, &unread);
    work.close();
    let drawn = drawn?;
    work.hold(Box::new((nr::Held(Some(scene.texture.clone())), target.clone(), drawn, depth.map(|depth| depth.hold))));
    Ok(target)
}
