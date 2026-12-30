//! When the game's own program is laid out in memory: ViceShot's menu, camera, wheels and texts go into it, before any of it runs.
use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{s, w};

use crate::say;

/// The one build all of it is made for, as Vodka names its copy, and as its headers say it.
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const MADE: u32 = 0x6AF7_83D4;
const SIZE: u32 = 0x0B06_D000;

#[repr(C)]
struct Text {
    bytes: u16,
    room: u16,
    at: *const u16,
}

/// `LDR_DLL_NOTIFICATION_DATA`.
#[repr(C)]
struct Loaded {
    flags: u32,
    whole: *const Text,
    name: *const Text,
    base: *mut c_void,
    size: u32,
}

type Notified = unsafe extern "system" fn(u32, *const Loaded, *mut c_void);
type Register = unsafe extern "system" fn(u32, Notified, *mut c_void, *mut *mut c_void) -> i32;

/// With Vodka's native engine the process's own program is the game's, with two parts more at its end: the first begins with this, and with the BLAKE3 of
/// the file it was made of. Nothing of the game has run when mods are loaded.
const NATIVE: (&[u8; 8], &[u8; 8]) = (b".pcdata\0", b"HUSTLER2");

/// Where the game's program lies, and which build it is, if the process's own program is one made for the native engine.
fn native() -> Option<(usize, String)> {
    // SAFETY: the process's own program, as Windows has laid it out; offsets as its own headers say them.
    unsafe {
        let base = GetModuleHandleW(None).ok()?.0 as usize;
        let long = |at: usize| (at as *const u32).read_unaligned() as usize;
        let headers = base + long(base + 0x3C);
        let half = |at: usize| usize::from((at as *const u16).read_unaligned());
        let parts = headers + 24 + half(headers + 20);
        let part = (0..half(headers + 6)).map(|i| parts + 40 * i).find(|&part| (part as *const [u8; 8]).read_unaligned() == *NATIVE.0)?;
        let data = base + long(part + 12);
        if long(part + 8) < 40 || (data as *const [u8; 8]).read_unaligned() != *NATIVE.1 {
            return None;
        }
        Some((base, ((data + 8) as *const [u8; 32]).read_unaligned().iter().map(|byte| format!("{byte:02x}")).collect()))
    }
}

/// Puts ViceShot's part into the game's program if it is there already, or else asks Windows to say when a file is laid out.
pub(crate) fn wait() -> Result<(), String> {
    if let Some((base, build)) = native() {
        if build != BUILD {
            return Err(format!("its program is of another build ({build})"));
        }
        say(format_args!("game: its program is the process's own, at {base:#x}"));
        put_in(base);
        return Ok(());
    }
    // SAFETY: a documented function of Windows's, with its signature; what it calls stays as long as the process.
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).map_err(|e| e.to_string())?;
        let register = GetProcAddress(ntdll, s!("LdrRegisterDllNotification")).ok_or("Windows does not say when files are laid out")?;
        let mut cookie = std::ptr::null_mut();
        match std::mem::transmute::<unsafe extern "system" fn() -> isize, Register>(register)(0, notified, std::ptr::null_mut(), &mut cookie) {
            0 => {
                say("game: waiting for its program");
                Ok(())
            }
            status => Err(format!("Windows refuses to say when files are laid out ({status:#x})")),
        }
    }
}

unsafe extern "system" fn notified(reason: u32, of: *const Loaded, _: *mut c_void) {
    const LOADED: u32 = 1;
    if reason != LOADED {
        return;
    }
    // SAFETY: Windows's own description of a file it has just laid out; headers as it has read them.
    unsafe {
        let of = &*of;
        let long = |at: usize| (at as *const u32).read_unaligned();
        let base = of.base as usize;
        let headers = base + long(base + 0x3C) as usize;
        if long(headers) != 0x4550 || long(headers + 8) != MADE || long(headers + 24 + 56) != SIZE {
            return;
        }
        say(format_args!("game: its program is laid out at {base:#x} ({})", String::from_utf16_lossy(std::slice::from_raw_parts((*of.name).at, usize::from((*of.name).bytes / 2)))));
        put_in(base);
    }
}

/// Into the build it is made for, at `base`, before any of it runs.
fn put_in(base: usize) {
    let language = std::env::var("LARP_GAME_LANGUAGE").ok().filter(|l| !l.is_empty()).unwrap_or_else(spoken);
    let _ = BASE.set(base);
    let put = std::panic::catch_unwind(|| larp_studio::install(BUILD, base, &language));
    say(format_args!("game: ViceShot's part is {} (language {language})", if put.is_ok() { "in" } else { "not in: a fault of ours" }));
}

fn spoken() -> String {
    let mut name = [0u16; 85];
    // SAFETY: a buffer of ours, as long as said.
    let long = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    String::from_utf16_lossy(&name[..(long.max(1) - 1) as usize])
}

static BASE: OnceLock<usize> = OnceLock::new();

type Matrix = [[f64; 4]; 4];

/// The camera in the world, and its projection, of the frame the calling thread draws, from the game's own record of it: as Vodka reads it for its frame
/// generation. For Super Resolution, which is told of neither.
pub(crate) fn camera() -> Option<(Matrix, Matrix)> {
    let base = *BASE.get()?;
    let v = larp_game::hooks::hooks(BUILD)?.viewports?;
    // SAFETY: the game's globals, in its program as it was recognised; the thread's own block of the game's, if it has one; the number is one of a record.
    let (matrix, [near, far, wide, aspect]) = unsafe {
        let long = |at: usize| (at as *const u32).read_unaligned() as usize;
        // Where Windows has put the number of the game's blocks (the directory's third address).
        let about = base + long(base + long(base + 0x3C) + 24 + 112 + 9 * 8);
        let number = ((about + 16) as *const usize).read_unaligned() as *const u32;
        let blocks: usize;
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) blocks, options(nostack, readonly, preserves_flags));
        let block = if blocks == 0 { 0 } else { ((blocks + 8 * number.read() as usize) as *const usize).read() };
        // (A thread without one is Vodka's, which draws for the game.)
        let draws = block == 0 || long(block + v.thread_flags) as u32 & v.thread_mask != 0;
        let which = ((base + v.index[usize::from(draws)]) as *const i32).read_volatile();
        let record = base + v.table + usize::try_from(which).ok().filter(|&i| i < 16)? * v.record;
        (((record + v.camera) as *const [[f32; 4]; 4]).read_volatile(), ((record + v.perspective) as *const [f32; 4]).read_volatile())
    };
    seen(matrix, [near.min(far), near.max(far)], wide, aspect)
}

/// Out of the record's: to the right, up, back, and where it is, each in a row; what is ahead has a negative depth, and the nearest is one on the picture.
fn seen(matrix: [[f32; 4]; 4], [near, far]: [f32; 2], degrees: f32, aspect: f32) -> Option<(Matrix, Matrix)> {
    let rows: [[f64; 3]; 4] = matrix.map(|row| [0, 1, 2].map(|i| f64::from(row[i])));
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let square = (0..3).all(|i| (0..3).all(|j| (dot(rows[i], rows[j]) - f64::from(u8::from(i == j))).abs() < 0.02));
    let (near, far, half, aspect) = (f64::from(near), f64::from(far), (f64::from(degrees) / 2.0).to_radians().tan(), f64::from(aspect));
    let there = near > 0.0 && far > near && far.is_finite() && half > 0.005 && half < 50.0 && aspect > 0.1 && aspect < 10.0;
    if !square || !there || !rows[3].iter().all(|n| n.is_finite()) {
        return None;
    }
    let to_world = [0, 1, 2, 3].map(|i| [rows[i][0], rows[i][1], rows[i][2], f64::from(u8::from(i == 3))]);
    let (a, b) = (near / (far - near), near * far / (far - near));
    Some((to_world, [[1.0 / (half * aspect), 0.0, 0.0, 0.0], [0.0, 1.0 / half, 0.0, 0.0], [0.0, 0.0, a, -1.0], [0.0, 0.0, b, 0.0]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_out_of_the_games_record() {
        // Turned by a quarter, at (10, 20, 30).
        let matrix = [[0.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [10.0, 20.0, 30.0, 1.0]];
        let (to_world, to_clip) = seen(matrix, [0.1, 5000.0], 90.0, 2.0).unwrap();
        assert_eq!(to_world[3], [10.0, 20.0, 30.0, 1.0]);
        let shown = |ahead: f64| (to_clip[2][2] * -ahead + to_clip[3][2]) / (to_clip[2][3] * -ahead);
        // (The record's numbers have four bytes.)
        assert!((shown(0.1) - 1.0).abs() < 1e-6 && shown(5000.0).abs() < 1e-6, "{} {}", shown(0.1), shown(5000.0));
        // As far to the side as ahead, on a picture twice as wide as high: half way to its edge.
        assert!((to_clip[0][0] - 0.5).abs() < 1e-9 && (to_clip[1][1] - 1.0).abs() < 1e-9);
        assert!(seen([[0.0; 4]; 4], [0.1, 5000.0], 90.0, 2.0).is_none());
        assert!(seen(matrix, [0.1, 5000.0], 0.0, 2.0).is_none());
    }
}
