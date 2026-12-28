//! Whether the photo studio is open.
//!
//! The engine has one object that leads the studio's camera, from the game's beginning to its end. A flag of it says that it leads now, and it has the
//! camera then: the object's own functions, which the engine calls every frame, do nothing without both (+0x737990).
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// Where the engine keeps the object, and the object's table of functions.
pub(super) const KEPT: usize = 0x98C_14C8;
pub(super) const TABLE: usize = 0x63D_97E0;
pub(super) const CAMERA: usize = 0x2D0;
pub(super) const STATE: usize = 0x434;
const LEADS: u8 = 2;

/// Two of the engine's functions say so: the one that has the object, and the beginning of one that asks for the flag.
const GIVES: (usize, &[u8]) = (0x4E6_BE00, &[0x48, 0x8B, 0x05, 0xC1, 0x56, 0xA5, 0x04, 0xC3]);
const ASKS: (usize, &[u8]) = (0x73_7990, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0xF6, 0x81, 0x34, 0x04, 0, 0, 0x02]);

/// Where the program is, if it is as above.
static BASE: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);

/// As of the frame that is drawn.
pub(crate) fn open() -> bool {
    OPEN.load(Relaxed)
}

/// Once for each frame, before anything of it is drawn.
///
/// # Safety
/// A thread of the engine's that draws.
pub(super) unsafe fn turn() {
    let base = BASE.load(Relaxed);
    // SAFETY: by contract; the program is as it was compared.
    let now = base != 0 && unsafe { leads(base + KEPT, base + TABLE) }.is_some();
    if OPEN.swap(now, Relaxed) != now {
        tracing::info!("photo studio: {}", if now { "open" } else { "closed" });
    }
    super::photo_menu::turn(now);
}

/// The object, if it leads a camera.
///
/// # Safety
/// The engine keeps its object, or nothing, at `kept`.
pub(super) unsafe fn leads(kept: usize, table: usize) -> Option<usize> {
    // SAFETY: by contract.
    unsafe {
        let object = (kept as *const usize).read_volatile();
        let does = object != 0
            && (object as *const usize).read() == table
            && ((object + STATE) as *const u8).read_volatile() & LEADS != 0
            && ((object + CAMERA) as *const usize).read_volatile() != 0;
        does.then_some(object)
    }
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    // SAFETY: both lie in the mapped program.
    let same = |(rva, code): (usize, &[u8])| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } == code;
    if same(GIVES) && same(ASKS) {
        BASE.store(base, Relaxed);
    } else {
        tracing::warn!("photo studio: the engine's code is another; what belongs to the studio stays off");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_open_while_the_engine_s_object_leads_a_camera() {
        let mut object = vec![0u64; 0x500 / 8];
        let table = 0x1234;
        let kept = object.as_mut_ptr() as usize;
        // SAFETY: this test's own.
        let asks = |at: usize| unsafe { leads(at, table) }.is_some();
        // SAFETY: as above.
        let set = |at: usize, value: u64| unsafe { ((kept + at) as *mut u64).write(value) };
        assert!(!asks(&raw const *Box::new(0usize) as usize), "there is no object yet");
        let at = &raw const kept as usize;
        assert!(!asks(at));
        set(0, table as u64);
        set(CAMERA, 7);
        assert!(!asks(at), "it does not lead");
        // (The flags lie in the upper half of their eight bytes.)
        set(STATE - 4, u64::from(LEADS) << 32);
        assert!(asks(at));
        set(CAMERA, 0);
        assert!(!asks(at), "it has no camera");
        set(CAMERA, 7);
        set(0, 1);
        assert!(!asks(at), "it is another object");
    }
}
