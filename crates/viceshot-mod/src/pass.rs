//! ViceShot's picture out of DLSS's, on the list DLSS was recorded on.
//!
//! Vodka's own textures change no state here: DLSS's picture is read and written the way DLSS wrote it (unordered access), and what DLSS read is read by a
//! compute program as DLSS did. Everything else is done with textures of ours. (Vodka describes its textures' states in the new way, which must not be
//! mixed with the old one on the same texture.) After DLSS, Vodka sets all of the list's state again, so that what ViceShot sets is gone for it.
use std::any::Any;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use larp_gpu::studio::{Depth, Mirrors, Scene, Turn};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::door::Map;
use crate::measure::{self, Measure};
use crate::{game, say};

const LEVEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/level.dxil"));
const SMALLER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/smaller.dxil"));
const TAKE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/take.dxil"));
const TAKE_DEPTH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/take_depth.dxil"));
const TAKE_GUIDES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/take_guides.dxil"));
const GIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/give.dxil"));
const READS: usize = 5;
const WRITES: usize = 4;
/// Programs a frame runs at most.
const RUNS: usize = 6;
const WIDE: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const TARGET: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
/// The state a frame's depth is in where ViceShot gets it.
const DEPTH: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

pub(crate) fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {e}")
}

/// What a frame needs until the card is through with it: the card writes the frame's number when it is.
pub(crate) struct Kit {
    views: ID3D12DescriptorHeap,
    number: u32,
    kept: Option<Box<dyn Any + Send>>,
}

/// How often in a row it may go wrong before ViceShot leaves the picture alone, until the studio is opened again.
const PATIENCE: u32 = 3;
static WRONG: AtomicU32 = AtomicU32::new(0);

pub(crate) struct Ours {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    level: ID3D12PipelineState,
    pub(crate) smaller: ID3D12PipelineState,
    take: ID3D12PipelineState,
    take_depth: ID3D12PipelineState,
    take_guides: ID3D12PipelineState,
    give: ID3D12PipelineState,
    step: usize,
    kits: Vec<Kit>,
    count: u32,
    through: ID3D12Resource,
    through_at: *const u32,
    /// Before and after ViceShot, of the picture's size.
    pictures: Option<([u32; 2], [ID3D12Resource; 2])>,
    depth: Option<([u32; 2], ID3D12Resource)>,
    guides: Option<([u32; 2], [ID3D12Resource; 4])>,
    /// How bright the picture is, and whether that was never found out.
    bright: ID3D12Resource,
    anew: bool,
    measure: Option<Measure>,
}
// SAFETY: the device's objects may be used from any thread, and one at a time has them.
unsafe impl Send for Ours {}

static OURS: Mutex<Option<Ours>> = Mutex::new(None);

pub(crate) fn barrier(texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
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
    }
}

/// What was written is there for whoever comes next: of no texture in particular.
fn written() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: ManuallyDrop::new(None) }) },
    }
}

/// How a program reads or writes a texture that was made in this format.
fn plain(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => WIDE,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_D16_UNORM => DXGI_FORMAT_R16_UNORM,
        format => format,
    }
}

impl Ours {
    fn new(device: &ID3D12Device) -> Result<Ours, String> {
        // SAFETY: plain creations.
        unsafe {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, TAKE).map_err(err("the root signature"))?;
            let pipeline = |code: &[u8]| {
                let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: ManuallyDrop::new(Some(root.clone())),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                };
                let made = device.CreateComputePipelineState::<ID3D12PipelineState>(&desc);
                ManuallyDrop::drop(&mut desc.pRootSignature);
                made.map_err(err("a pipeline"))
            };
            let through = room(device, D3D12_HEAP_TYPE_READBACK, 256)?;
            let mut at = std::ptr::null_mut();
            through.Map(0, None, Some(&mut at)).map_err(err("the frames' numbers"))?;
            at.cast::<u32>().write(0);
            Ok(Ours {
                level: pipeline(LEVEL)?,
                smaller: pipeline(SMALLER)?,
                take: pipeline(TAKE)?,
                take_depth: pipeline(TAKE_DEPTH)?,
                take_guides: pipeline(TAKE_GUIDES)?,
                give: pipeline(GIVE)?,
                step: device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize,
                root,
                device: device.clone(),
                kits: Vec::new(),
                count: 0,
                through,
                through_at: at.cast(),
                pictures: None,
                depth: None,
                guides: None,
                bright: texture(device, [2, 1], DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, READ)?,
                anew: true,
                measure: None,
            })
        }
    }

    /// The last frame the card is through with. What only the ones until then needed goes.
    fn through(&mut self) -> u32 {
        // SAFETY: mapped as long as it lives; the card writes whole numbers.
        let through = unsafe { self.through_at.read_volatile() };
        for kit in self.kits.iter_mut().filter(|kit| kit.number <= through) {
            kit.kept = None;
        }
        through
    }

    /// One the card is through with.
    fn kit(&mut self) -> Result<usize, String> {
        let through = self.through();
        if let Some(i) = self.kits.iter().position(|kit| kit.number <= through) {
            return Ok(i);
        }
        if self.kits.len() >= 64 {
            return Err("the card is through with none of the last frames".into());
        }
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: (RUNS * (READS + WRITES)) as u32,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            ..Default::default()
        };
        // SAFETY: a plain creation.
        let views = unsafe { self.device.CreateDescriptorHeap(&desc) }.map_err(err("views"))?;
        self.kits.push(Kit { views, number: 0, kept: None });
        Ok(self.kits.len() - 1)
    }

    /// Runs a program over `size` texels.
    ///
    /// # Safety
    /// An open list; the `run`th use of a kit nobody else has; the textures are in the states their views ask for and live until the list has run.
    pub(crate) unsafe fn run(
        &self, list: &ID3D12GraphicsCommandList, kit: &Kit, run: usize, program: &ID3D12PipelineState, size: [u32; 2], values: [u32; 2],
        reads: &[&ID3D12Resource], writes: &[&ID3D12Resource],
    ) {
        let first = run * (READS + WRITES);
        // SAFETY: the caller's; places inside the kit's heap.
        unsafe {
            let cpu = kit.views.GetCPUDescriptorHandleForHeapStart().ptr;
            let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu + self.step * (first + i) };
            for i in 0..READS {
                let of = reads.get(i).copied();
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: of.map_or(WIDE, |t| plain(t.GetDesc().Format)),
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                self.device.CreateShaderResourceView(of, Some(&desc), at(i));
            }
            for i in 0..WRITES {
                let of = writes.get(i).copied();
                let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: of.map_or(WIDE, |t| plain(t.GetDesc().Format)),
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                };
                self.device.CreateUnorderedAccessView(of, None::<&ID3D12Resource>, Some(&desc), at(READS + i));
            }
            let gpu = kit.views.GetGPUDescriptorHandleForHeapStart().ptr + (self.step * first) as u64;
            let constants = [size[0], size[1], values[0], values[1]];
            list.SetDescriptorHeaps(&[Some(kit.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(program);
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu });
            // (How bright it is, one group finds out for the whole picture.)
            let groups = if std::ptr::eq(program, &self.level) { [1, 1] } else { size.map(|n| n.div_ceil(8)) };
            list.Dispatch(groups[0], groups[1], 1);
        }
    }
}

pub(crate) fn room(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, bytes: u64) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    made(device, heap, &desc, D3D12_RESOURCE_STATE_COPY_DEST)
}

pub(crate) fn texture(device: &ID3D12Device, [width, height]: [u32; 2], format: DXGI_FORMAT, more: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: more,
        ..Default::default()
    };
    made(device, D3D12_HEAP_TYPE_DEFAULT, &desc, state)
}

fn made(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.map_err(err("room on the card"))?;
    made.ok_or_else(|| "no room on the card".into())
}

/// The camera in the world, and its projection, out of what the program told Ray Reconstruction. (Rows, and a matrix to their right.)
fn told(map: &Map) -> Option<([[f64; 4]; 4], [[f64; 4]; 4])> {
    let mut to_view = map.matrix(c"WorldToViewMatrix")?.map(|row| row.map(f64::from));
    let mut to_clip = map.matrix(c"ViewToClipMatrix")?.map(|row| row.map(f64::from));
    // What is ahead has a positive depth where the program traces its reflections itself, and a negative one everywhere else, here too.
    if to_clip[2][3] > 0.0 {
        to_view.iter_mut().for_each(|row| row[2] = -row[2]);
        to_clip[2] = to_clip[2].map(|n| -n);
    }
    let mut to_world = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            to_world[i][j] = to_view[j][i];
            to_world[3][j] -= to_view[3][i] * to_view[j][i];
        }
    }
    to_world[3][3] = 1.0;
    Some((to_world, to_clip))
}

/// Something went wrong with a frame of ours: the program has its picture all the same.
pub(crate) fn failed(why: &str) {
    let times = WRONG.fetch_add(1, Relaxed) + 1;
    if times <= PATIENCE {
        say(format_args!("pass: {why}; the picture stays DLSS's{}", if times == PATIENCE { ", until the studio is opened again" } else { "" }));
    }
    // Whatever of ours a list has that is not run yet stays for good: nobody knows when it is.
    std::mem::forget(OURS.lock().unwrap_or_else(PoisonError::into_inner).take());
}

/// Nothing is to be drawn: once the card is through with all of it, nothing of ours is left there.
fn rest(ours: &mut Option<Ours>) {
    WRONG.store(0, Relaxed);
    if ours.as_mut().is_some_and(|ours| ours.through() >= ours.count) {
        *ours = None;
        larp_gpu::studio::with(|studio| studio.rest());
    }
}

/// Draws ViceShot's picture over the one DLSS has just made, if the player has set anything.
///
/// # Safety
/// `list` is the open list DLSS was recorded on, and `map` what it was told.
pub(crate) unsafe fn after(list: *mut c_void, map: &Map) -> Result<(), String> {
    let Some(turn) = larp_gpu::studio::with(|studio| studio.turn()) else { return Ok(()) };
    let mut ours = OURS.lock().unwrap_or_else(PoisonError::into_inner);
    let measures = measure::due();
    let draws = match turn {
        Turn::Draw { depth } => Some(depth),
        Turn::Nothing => None,
    };
    if draws.is_none() && !measures {
        rest(&mut ours);
        return Ok(());
    }
    if WRONG.load(Relaxed) >= PATIENCE {
        return Ok(());
    }
    // SAFETY: by contract; borrowed pointers of the program's, which it keeps until the list has run.
    unsafe {
        let list = ID3D12GraphicsCommandList::from_raw_borrowed(&list).ok_or("no list")?;
        if list.GetType() != D3D12_COMMAND_LIST_TYPE_DIRECT {
            return Err("DLSS runs on a queue that only computes".into());
        }
        let output = map.resource(c"Output");
        let output = ID3D12Resource::from_raw_borrowed(&output).ok_or("DLSS has no picture")?;
        let desc = output.GetDesc();
        let whole = [desc.Width as u32, desc.Height];
        let size = match [map.number(c"OutWidth"), map.number(c"OutHeight")] {
            [Some(width), Some(height)] if width > 0 && height > 0 => [width.min(whole[0]), height.min(whole[1])],
            _ => whole,
        };
        let mut device: Option<ID3D12Device> = None;
        list.GetDevice(&mut device).map_err(err("the device"))?;
        let device = device.ok_or("no device")?;
        if ours.as_ref().is_none_or(|ours| ours.device != device) {
            // (Another device: whatever was of the last one is gone with it.)
            *ours = Some(Ours::new(&device)?);
        }
        let ours = ours.as_mut().expect("made above");
        let through = ours.through();
        let kit = ours.kit()?;
        let marks: ID3D12GraphicsCommandList2 = list.cast().map_err(err("the frames' numbers"))?;

        list.ResourceBarrier(&[written(), barrier(&ours.bright, READ, WRITE)]);
        ours.run(list, &ours.kits[kit], 0, &ours.level, size, [u32::from(ours.anew), 0], &[], &[output, &ours.bright]);
        list.ResourceBarrier(&[barrier(&ours.bright, WRITE, READ)]);
        ours.anew = false;
        let mut kept: Vec<Box<dyn Any + Send>> = vec![Box::new(ours.bright.clone())];
        if measures {
            let mut measure = match ours.measure.take().filter(|measure| measure.of == whole) {
                Some(measure) => measure,
                None => Measure::new(&device, whole)?,
            };
            measure.turn(ours, list, &ours.kits[kit], output, &ours.bright, through, ours.count + 1);
            kept.push(Box::new(measure.keeps()));
            ours.measure = Some(measure);
        }
        let drawn = match draws {
            Some(depth) => ours.draw(list, map, kit, output, size, depth, &mut kept),
            None => Ok(()),
        };
        list.ResourceBarrier(&[written()]);
        // The card says when it is through with all of this.
        ours.count += 1;
        let mark = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: ours.through.GetGPUVirtualAddress(), Value: ours.count };
        marks.WriteBufferImmediate(1, &mark, Some(&D3D12_WRITEBUFFERIMMEDIATE_MODE_MARKER_OUT));
        let number = ours.count;
        let kit = &mut ours.kits[kit];
        kit.number = number;
        kit.kept = Some(Box::new(kept));
        drawn?;
        WRONG.store(0, Relaxed);
        Ok(())
    }
}

impl Ours {
    /// ViceShot's picture. What it is made with goes to `kept`.
    ///
    /// # Safety
    /// As for [`after`]; `kit` is this frame's, and `output` DLSS's picture, of this `size`.
    #[expect(clippy::too_many_arguments)]
    unsafe fn draw(
        &mut self, list: &ID3D12GraphicsCommandList, map: &Map, kit: usize, output: &ID3D12Resource, size: [u32; 2], wants_depth: bool,
        kept: &mut Vec<Box<dyn Any + Send>>,
    ) -> Result<(), String> {
        let device = self.device.clone();
        let render = [map.number(c"DLSS.Render.Subrect.Dimensions.Width").unwrap_or(0), map.number(c"DLSS.Render.Subrect.Dimensions.Height").unwrap_or(0)];
        // (Super Resolution is not told of the camera: it is the game's own, then.)
        let camera = Some(()).filter(|()| wants_depth && render[0] > 0 && render[1] > 0).and_then(|()| told(map).or_else(game::camera));
        let depth_from = map.resource(c"Depth");
        let names = [c"GBuffer.Normals", c"GBuffer.Roughness", c"DLSS.Input.SpecularAlbedo", c"DLSS.Input.DiffuseAlbedo", c"DLSSD.SpecularHitDistance"];
        let guides_from = names.map(|name| map.resource(name));
        // SAFETY: by contract.
        unsafe {
            let depth_from = ID3D12Resource::from_raw_borrowed(&depth_from).filter(|_| camera.is_some());
            let [normals, roughness, specular, albedo, hit] = [0, 1, 2, 3, 4].map(|i| ID3D12Resource::from_raw_borrowed(&guides_from[i]));
            static SAID: std::sync::Once = std::sync::Once::new();
            if wants_depth {
                SAID.call_once(|| {
                    say(format_args!(
                        "pass: picture {size:?}, format {}; drawn at {render:?}; depth {}; camera at {:?}; normals {}, roughness {}, shine {}, paint {}, distance {}",
                        output.GetDesc().Format.0, depth_from.is_some(), camera.map(|(to_world, _)| to_world[3]),
                        normals.is_some(), roughness.is_some(), specular.is_some(), albedo.is_some(), hit.is_some(),
                    ));
                });
            }

            if self.pictures.as_ref().is_none_or(|(of, _)| *of != size) {
                // (The kits keep the ones they drew with.)
                let before = texture(&device, size, WIDE, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, READ)?;
                let after = texture(&device, size, WIDE, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, READ)?;
                self.pictures = Some((size, [before, after]));
            }
            let [before, target] = self.pictures.as_ref().map(|(_, both)| both.clone()).expect("made above");
            if depth_from.is_some() && self.depth.as_ref().is_none_or(|(of, _)| *of != render) {
                self.depth = Some((render, texture(&device, render, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, DEPTH)?));
            }
            let mirrors_from = match (normals, specular, albedo, hit) {
                (Some(normals), Some(specular), Some(albedo), Some(hit)) if depth_from.is_some() => Some([normals, roughness.unwrap_or(normals), specular, albedo, hit]),
                _ => None,
            };
            if mirrors_from.is_some() && self.guides.as_ref().is_none_or(|(of, _)| *of != render) {
                let one = |format| texture(&device, render, format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, READ);
                self.guides = Some((render, [one(WIDE)?, one(WIDE)?, one(WIDE)?, one(DXGI_FORMAT_R16_FLOAT)?]));
            }

            let kit = &self.kits[kit];
            kept.push(Box::new((before.clone(), target.clone())));
            list.ResourceBarrier(&[barrier(&before, READ, WRITE)]);
            self.run(list, kit, 1, &self.take, size, [0; 2], &[&self.bright], &[output, &before]);
            list.ResourceBarrier(&[barrier(&before, WRITE, READ)]);
            let depth = match (depth_from, camera, &self.depth) {
                (Some(from), Some((to_world, to_clip)), Some((_, to))) => {
                    kept.push(Box::new(to.clone()));
                    list.ResourceBarrier(&[barrier(to, DEPTH, WRITE)]);
                    self.run(list, kit, 2, &self.take_depth, render, [0; 2], &[from], &[to]);
                    list.ResourceBarrier(&[barrier(to, WRITE, DEPTH)]);
                    let jitter = [c"Jitter.Offset.X", c"Jitter.Offset.Y"].map(|name| map.part(name).unwrap_or(0.0));
                    Some(Depth { texture: to.clone(), size: render, to_world, to_clip, jitter, hold: Box::new(()) })
                }
                _ => None,
            };
            let mirrors = match (&mirrors_from, &self.guides) {
                (Some(from), Some((_, to))) => {
                    kept.push(Box::new(to.clone()));
                    list.ResourceBarrier(&[0, 1, 2, 3].map(|i| barrier(&to[i], READ, WRITE)));
                    self.run(list, kit, 3, &self.take_guides, render, [0, u32::from(roughness.is_some())], from, &[&to[0], &to[1], &to[2], &to[3]]);
                    list.ResourceBarrier(&[0, 1, 2, 3].map(|i| barrier(&to[i], WRITE, READ)));
                    let [faces, shine, paint, far] = to.clone();
                    Some(Mirrors { size: render, faces, shine, paint, far, glass: None })
                }
                _ => None,
            };
            list.ResourceBarrier(&[barrier(&target, READ, TARGET)]);
            let scene = Scene {
                device: &device,
                list,
                picture: &before,
                view: WIDE,
                linear: false,
                target: &target,
                format: WIDE,
                size,
                white: 0.0,
                depth: depth.as_ref(),
                mirrors: mirrors.as_ref(),
            };
            let drawn = larp_gpu::studio::with(|studio| studio.draw(&scene)).unwrap_or_else(|| Err("nobody draws".into()));
            list.ResourceBarrier(&[barrier(&target, TARGET, READ)]);
            kept.push(drawn?);
            self.run(list, kit, 4, &self.give, size, [0; 2], &[&before, &target, &self.bright], &[output]);
            Ok(())
        }
    }
}
