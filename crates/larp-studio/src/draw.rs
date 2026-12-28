//! What the player set, in the picture (`shaders/studio.hlsl`): the scene before the interface, which keeps its colours.
use std::any::Any;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use larp_gpu::studio::{Mirrors, Scene};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::photo_menu::{Look, TURN};
use crate::rush::{self, Rush};
use crate::soft::{self, Soft};
use crate::turning::{Depth, Turning};
use crate::wheels::Car;

const CORNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/corner.dxil"));
const TEXEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/texel.dxil"));
const SMALL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/small.dxil"));
const SOFT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/soft.dxil"));
const NEAR_STREAK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/near_streak.dxil"));
const STREAK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/streak.dxil"));
const NEARNESS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nearness.dxil"));
const CLOSED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/closed.dxil"));
const MARKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/marked.dxil"));
const UNMIXED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/unmixed.dxil"));
const NEAREST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nearest.dxil"));
const COMES_BY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/comes_by.dxil"));
const MIRRORED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/as_it_mirrors.dxil"));
const PASSED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/passed.dxil"));

/// The scene, the smaller pictures, the depth, what it takes for the world to go past, and what is known of what the car mirrors.
const VIEWS: usize = 2 + soft::PICTURES + rush::PICTURES + 5;
/// The world that goes past is made in parts (`IN_PARTS` in the program): each is a picture with fewer times in it, and while nothing moves they are laid
/// over each other, the newest counting for one in so many at the least.
const PARTS: u32 = 12;
/// So far (metres, and parts of one) may what the programs get be off, and still nothing has moved.
const STILL: f32 = 1e-4;
/// Values the programs get at once (`C`), and those that are set in the studio (`L`).
const CONSTANTS: usize = 4;
const LOOKS: usize = 100;

pub(crate) fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {e}")
}

/// A texture's change of state.
///
/// # Safety
/// An open list; the texture is in `from`, and lives until the list has run.
pub(crate) unsafe fn turn(list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    };
    // SAFETY: the caller's.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

pub(crate) fn texture(device: &ID3D12Device, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.map_err(err("a texture"))?;
    made.ok_or_else(|| "no texture".into())
}

/// What a draw of ours makes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Makes {
    /// The picture.
    Picture,
    /// The scene, smaller.
    Small,
    /// That one blurred, and its bright light.
    Soft,
    /// Its lights drawn out to both sides: a little, and then all the way.
    NearStreak,
    Streak,
    /// How near everything is; the nearest around; the nearest that comes by.
    Nearness,
    Closed,
    Marked,
    /// The scene without the edges of what is right beside.
    Unmixed,
    Nearest,
    ComesBy,
    /// The car with what it mirrors drawn out.
    Mirrored,
    /// The scene as the world goes past the car: the first part of it, and what is laid over that.
    First,
    Passed,
}

/// When the card is through with each draw, for a test that wants to know.
#[cfg(test)]
pub(crate) static CLOCK: std::sync::Mutex<Option<(ID3D12QueryHeap, u32)>> = std::sync::Mutex::new(None);

/// # Safety
/// An open list.
#[cfg(test)]
unsafe fn mark(list: &ID3D12GraphicsCommandList) {
    if let Some((heap, many)) = CLOCK.lock().unwrap().as_mut() {
        // SAFETY: the caller's; the heap has room for more than a picture's draws.
        unsafe { list.EndQuery(&*heap, D3D12_QUERY_TYPE_TIMESTAMP, *many) };
        *many += 1;
    }
}
#[cfg(not(test))]
unsafe fn mark(_: &ID3D12GraphicsCommandList) {}

/// What one list needs for itself: it is used again when nobody else has it.
struct Kit {
    views: ID3D12DescriptorHeap,
    target: ID3D12DescriptorHeap,
    looks: ID3D12Resource,
}

pub(crate) struct Pass {
    device: ID3D12Device,
    signature: ID3D12RootSignature,
    /// The pipelines for each format of what is drawn into.
    made: Vec<((DXGI_FORMAT, Makes), ID3D12PipelineState)>,
    kits: Vec<Arc<Kit>>,
    soft: Option<Arc<Soft>>,
    rush: Option<Arc<Rush>>,
    depth: Option<Arc<Depth>>,
    /// What the programs got for the first of the parts that are in the picture of the world that goes past, and how many are.
    parts: Option<([u32; LOOKS], [u32; 4], u32)>,
}

impl Pass {
    pub(crate) fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let views = [D3D12_DESCRIPTOR_RANGE1 {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: VIEWS as u32,
            // (The smaller pictures are drawn into while others of them are read.)
            Flags: D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE | D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE,
            ..Default::default()
        }];
        let parameters = [
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: CONSTANTS as u32, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_CBV,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1 { ShaderRegister: 1, ..Default::default() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER1 {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER1_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 { NumDescriptorRanges: 1, pDescriptorRanges: views.as_ptr() } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let stretch = [D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: D3D12_FLOAT32_MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        }];
        let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
            Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
            Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
                Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                    NumParameters: parameters.len() as u32,
                    pParameters: parameters.as_ptr(),
                    NumStaticSamplers: 1,
                    pStaticSamplers: stretch.as_ptr(),
                    Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
                },
            },
        };
        // SAFETY: descriptions that live for the calls.
        let signature = unsafe {
            let mut blob = None;
            D3D12SerializeVersionedRootSignature(&desc, &mut blob, None).map_err(err("the root signature"))?;
            let blob = blob.ok_or("no root signature")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            device.CreateRootSignature(0, bytes).map_err(err("the root signature"))?
        };
        Ok(Pass { device: device.clone(), signature, made: Vec::new(), kits: Vec::new(), soft: None, rush: None, depth: None, parts: None })
    }

    fn pipeline(&mut self, format: DXGI_FORMAT, makes: Makes) -> Result<ID3D12PipelineState, String> {
        if let Some((_, p)) = self.made.iter().find(|(of, _)| *of == (format, makes)) {
            return Ok(p.clone());
        }
        let code = |c: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: c.as_ptr().cast(), BytecodeLength: c.len() };
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(self.signature.clone())),
            VS: code(CORNER),
            PS: code(match makes {
                Makes::Picture => TEXEL,
                Makes::Small => SMALL,
                Makes::Soft => SOFT,
                Makes::NearStreak => NEAR_STREAK,
                Makes::Streak => STREAK,
                Makes::Nearness => NEARNESS,
                Makes::Closed => CLOSED,
                Makes::Marked => MARKED,
                Makes::Unmixed => UNMIXED,
                Makes::Nearest => NEAREST,
                Makes::ComesBy => COMES_BY,
                Makes::Mirrored => MIRRORED,
                Makes::First | Makes::Passed => PASSED,
            }),
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: if makes == Makes::Soft { 2 } else { 1 },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        // (All of them get the first one's way to blend: there is no other in a new description.)
        desc.RTVFormats[..desc.NumRenderTargets as usize].fill(format);
        let over = &mut desc.BlendState.RenderTarget[0];
        over.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        if makes == Makes::Passed {
            // Laid over what is there already, as much of it as the list says.
            over.BlendEnable = true.into();
            (over.SrcBlend, over.SrcBlendAlpha) = (D3D12_BLEND_BLEND_FACTOR, D3D12_BLEND_BLEND_FACTOR);
            (over.DestBlend, over.DestBlendAlpha) = (D3D12_BLEND_INV_BLEND_FACTOR, D3D12_BLEND_INV_BLEND_FACTOR);
            (over.BlendOp, over.BlendOpAlpha) = (D3D12_BLEND_OP_ADD, D3D12_BLEND_OP_ADD);
        }
        // SAFETY: a description that lives for the call, with programs of ours.
        let made = unsafe { self.device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc) };
        // SAFETY: the reference it took above, once.
        unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
        let made = made.map_err(err("a pipeline"))?;
        self.made.push(((format, makes), made.clone()));
        Ok(made)
    }

    /// One that no list has any more.
    fn kit(&mut self) -> Result<Arc<Kit>, String> {
        if let Some(kit) = self.kits.iter().find(|kit| Arc::strong_count(kit) == 1) {
            return Ok(kit.clone());
        }
        let heap = |kind, many, flags| D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: many, Flags: flags, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 4 * LOOKS as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let upload = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
        let mut looks: Option<ID3D12Resource> = None;
        // SAFETY: plain creations.
        let kit = unsafe {
            self.device
                .CreateCommittedResource(&upload, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_GENERIC_READ, None, &mut looks)
                .map_err(err("room for what is set"))?;
            let views = heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, VIEWS as u32, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE);
            let target = heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 1, D3D12_DESCRIPTOR_HEAP_FLAG_NONE);
            Arc::new(Kit {
                views: self.device.CreateDescriptorHeap(&views).map_err(err("views"))?,
                target: self.device.CreateDescriptorHeap(&target).map_err(err("a view"))?,
                looks: looks.ok_or("no room for what is set")?,
            })
        };
        self.kits.push(kit.clone());
        Ok(kit)
    }

    /// Draws `scene` as `look` has it. What comes back has to live until the list has run.
    pub(crate) fn record(&mut self, scene: &Scene, look: &Look, car: &Car) -> Result<Box<dyn Any + Send>, String> {
        let turning = match scene.depth {
            Some(depth) if look.asks_for_the_car() => Turning::of(&self.device, depth, car, look.rush, look.light != 0.0, &mut self.depth)?,
            _ => None,
        };
        if let (Some(turning), Some(depth)) = (&turning, scene.depth) {
            // SAFETY: the scene's list is open, and keeps both.
            unsafe { turning.take(scene.list, &depth.texture) };
        }
        self.draw(scene, look, turning)
    }

    fn draw(&mut self, scene: &Scene, look: &Look, turning: Option<Turning>) -> Result<Box<dyn Any + Send>, String> {
        let (list, size) = (scene.list, scene.size);
        let past = turning.as_ref().and_then(|turning| turning.past.as_ref());
        // (Where the world goes past, the wheels turn as fast as they roll.)
        let look = &Look { spin: past.map_or(look.spin, |past| look.spin.max(past.turns.min(TURN))), ..*look };
        // (The lists that still have the others keep them.)
        self.soft.take_if(|soft| soft.of != size || !look.looks_around());
        if self.soft.is_none() && look.looks_around() {
            self.soft = Some(Arc::new(Soft::new(&self.device, size)?));
        }
        let soft = self.soft.clone();
        // (Of the same size as the depth, or they are of another frame.)
        let mirrors = scene.mirrors.filter(|m| past.is_some_and(|past| past.by != [0.0; 3]) && turning.as_ref().is_some_and(|turning| turning.size == m.size));
        let of = turning.as_ref().filter(|_| past.is_some()).map(|turning| ([size, turning.size], mirrors.is_some()));
        self.rush.take_if(|rush| Some(rush.of) != of);
        if let (None, Some(of)) = (&self.rush, of) {
            self.rush = Some(Arc::new(Rush::new(&self.device, of)?));
            self.parts = None;
        }
        let rush = self.rush.clone();
        let (mut before, mut passed) = (Vec::new(), None);
        if rush.is_some() {
            let all = [(4, Makes::Nearness), (5, Makes::Closed), (0, Makes::Marked), (7, Makes::Unmixed), (1, Makes::Nearest), (2, Makes::ComesBy), (6, Makes::Mirrored)];
            for (i, makes) in all.into_iter().filter(|&(_, makes)| makes != Makes::Mirrored || mirrors.is_some()) {
                before.push((i, self.pipeline(rush::FORMATS[i], makes)?));
            }
            passed = Some([self.pipeline(rush::FORMATS[3], Makes::First)?, self.pipeline(rush::FORMATS[3], Makes::Passed)?]);
        }
        let picture = self.pipeline(scene.format, Makes::Picture)?;
        let mut passes = Vec::new();
        if soft.is_some() {
            passes.push((self.pipeline(soft::FORMAT, Makes::Small)?, soft::SCENE));
            passes.push((self.pipeline(soft::FORMAT, Makes::Soft)?, soft::BLURRED));
            if look.streaks > 0.0 {
                passes.push((self.pipeline(soft::FORMAT, Makes::NearStreak)?, soft::NEAR_STREAK));
                passes.push((self.pipeline(soft::FORMAT, Makes::Streak)?, soft::STREAK));
            }
        }
        let kit = self.kit()?;
        let part = rush.as_ref().map(|_| self.part(scene, look, turning.as_ref(), mirrors));
        if let (Some(part), Some([first, more])) = (part, passed) {
            before.push((3, if part == 0 { first } else { more }));
        }
        let constants = self.fill(&kit, scene, look, soft.as_deref(), rush.as_deref(), turning.as_ref(), mirrors, part);
        if constants.is_err() {
            // (That part is in no picture.)
            self.parts = None;
        }
        let constants = constants?;
        let room = |[width, height]: [u32; 2]| {
            let whole = D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() };
            (whole, RECT { right: width as i32, bottom: height as i32, ..Default::default() })
        };
        // SAFETY: an open list of the caller's; whatever it uses is kept by what comes back, or by the caller.
        unsafe {
            list.SetDescriptorHeaps(&[Some(kit.views.clone())]);
            list.SetGraphicsRootSignature(&self.signature);
            list.SetGraphicsRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootConstantBufferView(1, kit.looks.GetGPUVirtualAddress());
            list.SetGraphicsRootDescriptorTable(2, kit.views.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            mark(list);
            list.OMSetBlendFactor(Some(&[1.0 / (part.unwrap_or(0) + 1).min(PARTS) as f32; 4]));
            if let Some(rush) = &rush {
                for &(i, ref pipeline) in &before {
                    let (whole, inside) = room(rush.sizes[i]);
                    list.RSSetViewports(&[whole]);
                    list.RSSetScissorRects(&[inside]);
                    rush.set.fill(list, i..i + 1, || {
                        list.SetPipelineState(pipeline);
                        list.DrawInstanced(3, 1, 0, 0);
                    });
                    mark(list);
                }
            }
            if let Some(soft) = &soft {
                let (whole, inside) = room(soft.size);
                list.RSSetViewports(&[whole]);
                list.RSSetScissorRects(&[inside]);
                for (pipeline, which) in passes {
                    soft.set.fill(list, which, || {
                        list.SetPipelineState(&pipeline);
                        list.DrawInstanced(3, 1, 0, 0);
                    });
                }
            }
            let (whole, inside) = room(size);
            let target = kit.target.GetCPUDescriptorHandleForHeapStart();
            list.RSSetViewports(&[whole]);
            list.RSSetScissorRects(&[inside]);
            list.OMSetRenderTargets(1, Some(&target), false, None);
            list.SetPipelineState(&picture);
            list.DrawInstanced(3, 1, 0, 0);
            mark(list);
        }
        Ok(Box::new((kit, soft, rush, turning.map(|turning| turning.depth), mirrors.cloned())))
    }

    /// The how manieth part this is of a picture of the world that goes past: nought where something has moved.
    fn part(&mut self, scene: &Scene, look: &Look, turning: Option<&Turning>, mirrors: Option<&Mirrors>) -> u32 {
        let mut now = values(look, turning, [mirrors.is_some(), mirrors.is_some_and(|m| m.glass.is_some())]);
        // (How far off its place the depth is, is another for each picture, and the others know of it.)
        (now[31], now[99]) = (0, 0);
        let of = [scene.size[0], scene.size[1], scene.white.to_bits(), scene.format.0 as u32];
        let part = match &self.parts {
            Some((first, was, many)) if *was == of && same(first, &now) => many + 1,
            _ => 0,
        };
        match &mut self.parts {
            Some((_, _, many)) if part > 0 => *many = part,
            parts => *parts = Some((now, of, 0)),
        }
        if part == PARTS {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::info!("photo studio: the world that goes past has all its parts"));
        }
        part
    }

    /// Makes the views, and says what is set; the values the programs get at once.
    fn fill(
        &self, kit: &Kit, scene: &Scene, look: &Look, soft: Option<&Soft>, rush: Option<&Rush>, turning: Option<&Turning>,
        mirrors: Option<&Mirrors>, part: Option<u32>,
    ) -> Result<[u32; CONSTANTS], String> {
        const IN_PARTS: u32 = 8;
        const LINEAR: u32 = 1;
        const LOOK_AROUND: u32 = 2;
        const GOES_PAST: u32 = 4;
        let small = |i: usize| soft.map(|soft| (&soft.set.all[i], soft::FORMAT));
        let past = |i: usize| rush.map(|rush| (&rush.set.all[i], rush::FORMATS[i]));
        let depth = turning.map(|turning| (&turning.depth.texture, turning.depth.format));
        let wide = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let mirrors = mirrors.map_or([None; 5], |m| {
            let glass = m.glass.as_ref().map(|glass| (glass, DXGI_FORMAT_R32_FLOAT));
            [Some((&m.faces, wide)), Some((&m.shine, wide)), Some((&m.paint, wide)), Some((&m.far, DXGI_FORMAT_R16_FLOAT)), glass]
        });
        let all: [Option<(&ID3D12Resource, DXGI_FORMAT)>; VIEWS] =
            [Some((scene.picture, scene.view)), small(0), small(1), small(2), small(3), small(4), depth, past(0), past(1), past(2), past(3), past(4), past(5), past(6), mirrors[0], mirrors[1], mirrors[2], mirrors[3], mirrors[4], past(7)];
        // SAFETY: nobody else has the kit, and the card is through with it; as many views as it has room for.
        unsafe {
            let first = kit.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            for (i, view) in all.into_iter().enumerate() {
                // (One of nothing where there is nothing.)
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: view.map_or(soft::FORMAT, |(_, format)| format),
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i };
                self.device.CreateShaderResourceView(view.map(|(texture, _)| texture), Some(&desc), at);
            }
            self.device.CreateRenderTargetView(scene.target, None, kit.target.GetCPUDescriptorHandleForHeapStart());
            let mut to = std::ptr::null_mut();
            kit.looks.Map(0, Some(&D3D12_RANGE::default()), Some(&mut to)).map_err(err("what is set"))?;
            to.cast::<[u32; LOOKS]>().write(values(look, turning, [mirrors[0].is_some(), mirrors[4].is_some()]));
            kit.looks.Unmap(0, None);
        }
        let what = if scene.linear { LINEAR } else { 0 } | if soft.is_some() { LOOK_AROUND } else { 0 } | if rush.is_some() { GOES_PAST } else { 0 }
            | part.map_or(0, |part| IN_PARTS | (part & 0xffff) << 8);
        let [width, height] = scene.size.map(|n| (n as f32).to_bits());
        Ok([what, scene.white.to_bits(), width, height])
    }
}

/// Whether nothing has moved between the two, and nothing else is set.
fn same(a: &[u32; LOOKS], b: &[u32; LOOKS]) -> bool {
    a.iter().zip(b).all(|(&a, &b)| {
        let [x, y] = [a, b].map(f32::from_bits);
        a == b || x.is_normal() && y.is_normal() && (x - y).abs() <= STILL * x.abs().max(1.0) || (x - y).abs() <= STILL && x.abs().max(y.abs()) > 1e-30
    })
}

/// What the programs get of the photo studio, as `L` has it.
fn values(look: &Look, turning: Option<&Turning>, mirrors: [bool; 2]) -> [u32; LOOKS] {
    let mut all = [0; LOOKS];
    // (Wheels that do not turn are as they are; but the car's room does not go down to its tyres.)
    let wheels = turning.filter(|turning| look.spin > 0.0 || turning.past.is_some()).map_or(&[][..], |turning| &turning.wheels);
    let f = f32::to_bits;
    all[..24].copy_from_slice(&[
        wheels.len() as u32, look.mood, look.mono, look.tones,
        look.streak_colour, look.leak, look.bokeh, look.blur,
        f(look.bars), f(look.tape), f(look.spin), f(look.mood_strength),
        f(look.clarity), f(look.vibrance), f(look.fade), f(look.halo),
        f(look.blur_strength), f(look.level), f(look.tones_strength), f(look.streaks),
        f(look.leak_strength), f(look.light.exp2()), 0, 0,
    ]);
    if let Some(turning) = turning {
        all[22..24].copy_from_slice(&turning.size.map(|n| f(n as f32)));
        all[24..28].copy_from_slice(&turning.view.map(f));
        all[28..31].copy_from_slice(&turning.up.map(f));
        [all[31], all[99]] = turning.jitter.map(f);
        for (to, wheel) in all[32..64].chunks_exact_mut(8).zip(wheels) {
            to.copy_from_slice(&wheel.map(f));
        }
        if let Some(past) = &turning.past {
            all[64..67].copy_from_slice(&past.by.map(f));
            all[68..71].copy_from_slice(&past.middle.map(f));
            all[72..84].copy_from_slice(&past.sides.as_flattened().iter().map(|&n| f(n)).collect::<Vec<_>>());
            all[84..88].copy_from_slice(&past.road.map(f));
            for (to, axis) in all[88..100].chunks_exact_mut(4).zip(turning.axes) {
                to[..3].copy_from_slice(&axis.map(f));
            }
            for (i, there) in [91, 95].into_iter().zip(mirrors) {
                all[i] = f(if there { 1.0 } else { 0.0 });
            }
        }
    }
    all
}

#[cfg(test)]
mod tests;
