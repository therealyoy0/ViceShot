//! Between the program and what it asks NVIDIA's library for by name.
use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};
use windows::core::{PCWSTR, w};

use crate::{name_of, pads, pass, say};

type Find = unsafe extern "system" fn(HMODULE, *const u8) -> usize;
type Create = unsafe extern "C" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> u32;
type Evaluate = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *const c_void) -> u32;
type Release = unsafe extern "C" fn(*mut c_void) -> u32;
type Allocate = unsafe extern "C" fn(*mut *mut c_void) -> u32;

static FIND: AtomicUsize = AtomicUsize::new(0);
static CREATE: AtomicUsize = AtomicUsize::new(0);
static EVALUATE: AtomicUsize = AtomicUsize::new(0);
static RELEASE: AtomicUsize = AtomicUsize::new(0);
static CORE: AtomicUsize = AtomicUsize::new(0);
/// NVIDIA's numbers for what scales a picture up: Super Resolution, and Ray Reconstruction.
const SCALES: [i32; 2] = [1, 13];
/// Which of the features the program has made is one of those.
static MADE: Mutex<Option<HashMap<usize, i32>>> = Mutex::new(None);

/// Puts [`find`] where Vodka keeps the address of `GetProcAddress`, and [`pads::state`] where it keeps that of `XInputGetState`. Vodka is the program
/// itself, or, with its native engine, the library beside the game's program.
///
/// # Safety
/// Nothing else changes the program's table meanwhile.
pub(crate) unsafe fn open() -> Result<(), String> {
    // SAFETY: plain lookups, which take no reference; the rest is the caller's.
    unsafe {
        let native = GetModuleHandleW(w!("hustler_game.dll"));
        if native.is_ok() {
            say("door: Vodka's native engine");
        }
        let vodka = native.or_else(|_| GetModuleHandleW(PCWSTR::null())).map_err(|e| e.to_string())?.0 as usize;
        instead(vodka, c"GetProcAddress", find as *const () as usize, &FIND)?;
        if let Err(why) = instead(vodka, c"XInputGetState", pads::state as *const () as usize, &pads::STATE) {
            say(format_args!("door: {why}"));
        }
    }
    Ok(())
}

/// # Safety
/// As for [`open`]; `base` is a file Windows has laid out, and `ours` has the signature of the function with that name.
unsafe fn instead(base: usize, wanted: &CStr, ours: usize, original: &AtomicUsize) -> Result<(), String> {
    // SAFETY: the caller's; offsets as its own headers say them.
    unsafe {
        let long = |at: usize| (at as *const u32).read_unaligned() as usize;
        let headers = base + long(base + 0x3C);
        let imports = long(headers + 24 + 112 + 8);
        if long(headers) != 0x4550 || imports == 0 {
            return Err("the program has no table of what it asks for".into());
        }
        let mut file = base + imports;
        while long(file + 12) != 0 {
            let (names, places) = (long(file), long(file + 16));
            for i in (0..).step_by(8) {
                let name = ((base + names + i) as *const u64).read_unaligned();
                if names == 0 || name == 0 {
                    break;
                }
                if name >> 63 != 0 || CStr::from_ptr((base + name as usize + 2) as *const _) != wanted {
                    continue;
                }
                let place = (base + places + i) as *mut usize;
                let mut was = PAGE_PROTECTION_FLAGS::default();
                VirtualProtect(place.cast(), 8, PAGE_READWRITE, &mut was).map_err(|e| e.to_string())?;
                original.store(place.read(), Release);
                place.write(ours);
                let _ = VirtualProtect(place.cast(), 8, was, &mut was);
                return Ok(());
            }
            file += 20;
        }
        Err(format!("the program does not ask for {}", wanted.to_string_lossy()))
    }
}

/// # Safety
/// As for `GetProcAddress`.
unsafe fn found(module: HMODULE, name: *const u8) -> usize {
    // SAFETY: Windows's own function (or that of whoever was here before), as [`open`] found it.
    unsafe { std::mem::transmute::<usize, Find>(FIND.load(Acquire))(module, name) }
}

/// `GetProcAddress`, for the program: the same as ever, but for two functions of NVIDIA's core and the one that ends what the first began, and for the one
/// that says which buttons of a pad are down.
unsafe extern "system" fn find(module: HMODULE, name: *const u8) -> usize {
    // SAFETY: the caller's.
    let theirs = unsafe { found(module, name) };
    // (Below that it is a number.)
    if theirs == 0 || (name as usize) < 0x1_0000 {
        return theirs;
    }
    // SAFETY: a name, then.
    let name = unsafe { CStr::from_ptr(name.cast()) };
    const NVIDIAS: &[&str] = &["_nvngx.dll", "nvngx.dll"];
    const SDLS: &[&str] = &["SDL3.dll"];
    let (keep, ours, files) = match name.to_bytes() {
        b"NVSDK_NGX_D3D12_CreateFeature" => (&CREATE, create as *const () as usize, NVIDIAS),
        b"NVSDK_NGX_D3D12_EvaluateFeature" => (&EVALUATE, evaluate as *const () as usize, NVIDIAS),
        b"NVSDK_NGX_D3D12_ReleaseFeature" => (&RELEASE, release as *const () as usize, NVIDIAS),
        b"SDL_GetGamepadButton" => (&pads::BUTTON, pads::button as *const () as usize, SDLS),
        _ => return theirs,
    };
    let of = name_of(module);
    if !of.rsplit('\\').next().is_some_and(|file| files.iter().any(|name| file.eq_ignore_ascii_case(name))) {
        return theirs;
    }
    keep.store(theirs, Release);
    if files == NVIDIAS {
        CORE.store(module.0 as usize, Release);
    }
    say(format_args!("door: {} of {of}", name.to_string_lossy()));
    ours
}

unsafe extern "C" fn create(list: *mut c_void, feature: i32, params: *mut c_void, handle: *mut *mut c_void) -> u32 {
    // SAFETY: NVIDIA's own, with what the program gave.
    let result = unsafe { std::mem::transmute::<usize, Create>(CREATE.load(Acquire))(list, feature, params, handle) };
    if succeeded(result) && SCALES.contains(&feature) && !handle.is_null() {
        // SAFETY: written by the call.
        let made = unsafe { handle.read() } as usize;
        MADE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(made, feature);
        say(format_args!("door: {} made", if feature == 13 { "Ray Reconstruction" } else { "Super Resolution" }));
    }
    result
}

unsafe extern "C" fn release(handle: *mut c_void) -> u32 {
    if let Some(made) = MADE.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        made.remove(&(handle as usize));
    }
    // SAFETY: NVIDIA's own, with what the program gave.
    unsafe { std::mem::transmute::<usize, Release>(RELEASE.load(Acquire))(handle) }
}

unsafe extern "C" fn evaluate(list: *mut c_void, handle: *const c_void, params: *mut c_void, progress: *const c_void) -> u32 {
    // SAFETY: NVIDIA's own, with what the program gave.
    let result = unsafe { std::mem::transmute::<usize, Evaluate>(EVALUATE.load(Acquire))(list, handle, params, progress) };
    let scales = MADE.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|made| made.contains_key(&(handle as usize)));
    if succeeded(result) && scales && !params.is_null() {
        // (Whatever goes wrong with us, the program has its picture.)
        let drawn = std::panic::catch_unwind(|| match Map::of(params) {
            // SAFETY: the program's open list, which NVIDIA's library has just written to.
            Some(map) => unsafe { pass::after(list, &map) },
            None => Err("the parameters are not laid out as known".into()),
        });
        let why = match drawn {
            Ok(Ok(())) => return result,
            Ok(Err(why)) => why,
            Err(_) => "a fault of ours".into(),
        };
        pass::failed(&why);
    }
    result
}

fn succeeded(result: u32) -> bool {
    result & 0xFFF0_0000 != 0xBAD0_0000
}

/// `NVSDK_NGX_Parameter`, a C++ object: where the readers are in its table. (Declared: eight that set, then the same eight that get. The compiler lays the
/// ones of one name out backwards.)
#[derive(Clone, Copy)]
struct Layout {
    set_u32: usize,
    set_f32: usize,
    u32: usize,
    f32: usize,
    d3d12: usize,
    pointer: usize,
}
const LAYOUTS: [Layout; 2] =
    [Layout { set_u32: 4, set_f32: 6, u32: 12, f32: 14, d3d12: 9, pointer: 8 }, Layout { set_u32: 3, set_f32: 1, u32: 11, f32: 9, d3d12: 14, pointer: 15 }];

/// What the program told DLSS about this frame.
pub(crate) struct Map {
    params: *mut c_void,
    layout: Layout,
}

impl Map {
    fn of(params: *mut c_void) -> Option<Map> {
        static LAYOUT: OnceLock<Option<Layout>> = OnceLock::new();
        let layout = (*LAYOUT.get_or_init(probe))?;
        Some(Map { params, layout })
    }

    fn slot(&self, i: usize) -> usize {
        // SAFETY: an object of NVIDIA's, whose table has seventeen places.
        unsafe { self.params.cast::<*const usize>().read().add(i).read() }
    }

    fn get(&self, i: usize, name: &CStr) -> Option<u64> {
        let mut out = 0u64;
        // SAFETY: a reader of the table, a name, and room for the widest of what they write.
        let result = unsafe {
            std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *const u8, *mut u64) -> u32>(self.slot(i))(self.params, name.as_ptr().cast(), &mut out)
        };
        succeeded(result).then_some(out)
    }

    pub(crate) fn number(&self, name: &CStr) -> Option<u32> {
        self.get(self.layout.u32, name).map(|n| n as u32)
    }

    pub(crate) fn part(&self, name: &CStr) -> Option<f32> {
        self.get(self.layout.f32, name).map(|n| f32::from_bits(n as u32))
    }

    pub(crate) fn resource(&self, name: &CStr) -> *mut c_void {
        self.get(self.layout.d3d12, name).unwrap_or(0) as *mut c_void
    }

    pub(crate) fn matrix(&self, name: &CStr) -> Option<[[f32; 4]; 4]> {
        let at = self.get(self.layout.pointer, name)? as *const [[f32; 4]; 4];
        // SAFETY: what the program gave NVIDIA's library to read in the call that has just returned, on its own stack still.
        (!at.is_null()).then(|| unsafe { at.read_unaligned() })
    }
}

/// Writes two values into parameters of our own and reads them back, one way and the other.
fn probe() -> Option<Layout> {
    let core = HMODULE(CORE.load(Acquire) as *mut c_void);
    // SAFETY: the core's own functions; the parameters are ours from beginning to end.
    unsafe {
        let [allocate, destroy] = [c"NVSDK_NGX_D3D12_AllocateParameters", c"NVSDK_NGX_D3D12_DestroyParameters"].map(|name| found(core, name.as_ptr().cast()));
        if allocate == 0 || destroy == 0 {
            return None;
        }
        LAYOUTS.into_iter().find(|&layout| {
            let mut params = std::ptr::null_mut();
            if !succeeded(std::mem::transmute::<usize, Allocate>(allocate)(&mut params)) || params.is_null() {
                return false;
            }
            let map = Map { params, layout };
            std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *const u8, u32)>(map.slot(layout.set_u32))(params, c"viceshot.u32".as_ptr().cast(), 0x1234_5678);
            std::mem::transmute::<usize, unsafe extern "C" fn(*mut c_void, *const u8, f32)>(map.slot(layout.set_f32))(params, c"viceshot.f32".as_ptr().cast(), 2.5);
            let whole = map.number(c"viceshot.u32") == Some(0x1234_5678) && map.part(c"viceshot.f32") == Some(2.5);
            std::mem::transmute::<usize, Release>(destroy)(params);
            whole
        })
    }
}
