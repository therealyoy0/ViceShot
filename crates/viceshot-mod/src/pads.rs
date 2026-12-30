//! The free camera has the pad's cross while the studio's interface is hidden: the program is told that nobody presses it.
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub(crate) static BUTTON: AtomicUsize = AtomicUsize::new(0);
pub(crate) static STATE: AtomicUsize = AtomicUsize::new(0);

/// In the order of [`larp_studio::BUTTONS`] (Y, then the cross up, down, to the left and to the right): SDL's numbers for them (`SDL_GamepadButton`: the
/// one above of the four), and XInput's.
const SDLS: [i32; 5] = [3, 11, 12, 13, 14];
const XINPUTS: [u16; 5] = [0x8000, 0x0001, 0x0002, 0x0004, 0x0008];

type Button = unsafe extern "C" fn(*mut c_void, i32) -> bool;
type State = unsafe extern "system" fn(u32, *mut Pad) -> u32;

/// `XINPUT_STATE`.
#[repr(C)]
pub(crate) struct Pad {
    number: u32,
    buttons: u16,
    moved: [u8; 10],
}

fn bits(down: impl Fn(usize) -> bool) -> u32 {
    (0..5).filter(|&i| down(i)).map(|i| larp_studio::BUTTONS[i]).sum()
}

/// What is held on every pad together, once this one has said so. (Who has stopped saying anything holds nothing.)
fn together(which: usize, held: u32) -> u32 {
    static HELD: Mutex<Vec<(usize, u32, Instant)>> = Mutex::new(Vec::new());
    let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    all.retain(|&(of, _, when)| of != which && now.duration_since(when) < Duration::from_millis(500));
    all.push((which, held, now));
    all.iter().fold(0, |sum, (_, held, _)| sum | held)
}

/// `SDL_GetGamepadButton`.
pub(crate) unsafe extern "C" fn button(pad: *mut c_void, which: i32) -> bool {
    // SAFETY: SDL's own, with what the program gave, and other buttons of the same pad.
    let down = |which| unsafe { std::mem::transmute::<usize, Button>(BUTTON.load(Acquire))(pad, which) };
    let Some(i) = SDLS.iter().position(|&n| n == which).filter(|_| larp_studio::listens()) else { return down(which) };
    let held = bits(|i| down(SDLS[i]));
    let seen = larp_studio::buttons(together(pad as usize, held));
    held & seen & larp_studio::BUTTONS[i] != 0
}

/// `XInputGetState`.
pub(crate) unsafe extern "system" fn state(which: u32, pad: *mut Pad) -> u32 {
    // SAFETY: Windows's own, with what the program gave; written if it says nought.
    unsafe {
        let result = std::mem::transmute::<usize, State>(STATE.load(Acquire))(which, pad);
        if result == 0 && !pad.is_null() && larp_studio::listens() {
            let held = bits(|i| (*pad).buttons & XINPUTS[i] != 0);
            let seen = larp_studio::buttons(together(which as usize, held));
            for i in (0..5).filter(|&i| seen & larp_studio::BUTTONS[i] == 0) {
                (*pad).buttons &= !XINPUTS[i];
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pad of SDL's that is told what it holds.
    unsafe extern "C" fn holds(pad: *mut c_void, which: i32) -> bool {
        // SAFETY: the test's own number.
        unsafe { *(pad as *const u32) >> which & 1 != 0 }
    }

    #[test]
    fn a_pad_is_as_it_is_while_the_camera_is_the_games() {
        BUTTON.store(holds as *const () as usize, Release);
        let mut pad = 1u32 << 11 | 1 << 3 | 1;
        let at = (&raw mut pad).cast();
        // SAFETY: the pad above.
        let down: Vec<i32> = (0..20).filter(|&i| unsafe { button(at, i) }).collect();
        assert_eq!(down, [0, 3, 11]);
    }

    #[test]
    fn two_pads_hold_what_either_does() {
        let [y, up, ..] = larp_studio::BUTTONS;
        assert_eq!(together(1, y), y);
        assert_eq!(together(2, up), y | up);
        assert_eq!(together(1, 0), up);
        assert_eq!(size_of::<Pad>(), 16);
    }
}
