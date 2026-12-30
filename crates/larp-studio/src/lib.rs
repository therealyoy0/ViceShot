//! The photo studio's settings of ours: in its own menu ([`photo_menu`]), and in the picture ([`draw`]).
//!
//! Everything here is of one build of the game. Whatever is not as it was read stays the game's own.
use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering::Release};

use larp_game::hooks::Function;
use larp_gpu::studio::{Scene, Turn};

mod draw;
mod free_camera;
mod photo_lamps;
mod photo_menu;
mod photo_studio;
mod rush;
mod soft;
#[cfg(test)]
mod testgpu;
mod turning;
mod wheels;

pub use free_camera::{buttons, listens};
/// The pad's buttons that [`buttons`] knows, as the title is told of them: Y, then the cross up, down, to the left and to the right.
pub const BUTTONS: [u32; 5] = [free_camera::Y, free_camera::UP, free_camera::DOWN, free_camera::LEFT, free_camera::RIGHT];

/// Whether the studio is open, as of the last frame.
pub fn is_open() -> bool {
    photo_studio::open()
}

/// The program all of this is of.
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Puts all of it into the title's image (`blake3_hex`) at `base`, if it is the one it is made for. `language`: what the game speaks ("fr-FR").
/// Call it before the title runs.
pub fn install(blake3_hex: &str, base: usize, language: &str) {
    if blake3_hex != BUILD {
        return;
    }
    // SAFETY: the mapped image of `BUILD`, before the title runs; every part compares the code it is about.
    unsafe {
        photo_studio::install(base);
        photo_lamps::install(base);
        wheels::install(base);
        free_camera::install(base);
        photo_menu::install(base, language);
    }
    larp_gpu::studio::install(Box::new(Studio::default()));
}

/// What the presenter asks.
#[derive(Default)]
struct Studio {
    pass: Option<draw::Pass>,
    look: Option<photo_menu::Look>,
}

impl larp_gpu::studio::Studio for Studio {
    fn turn(&mut self) -> Turn {
        // SAFETY: a present: the title runs, and its program is the one that was compared.
        unsafe { photo_studio::turn() };
        self.look = photo_menu::look();
        match self.look {
            Some(look) => Turn::Draw { depth: look.asks_for_the_car() },
            None => Turn::Nothing,
        }
    }

    fn draw(&mut self, scene: &Scene) -> Result<Box<dyn Any + Send>, String> {
        let look = self.look.ok_or("nothing is set")?;
        let pass = match &mut self.pass {
            Some(pass) => pass,
            none => none.insert(draw::Pass::new(scene.device)?),
        };
        pass.record(scene, &look, &wheels::car())
    }

    fn rest(&mut self) {
        self.pass = None;
    }
}

/// Puts `ours` before a function of the engine's, which can be called through `original` from then on.
///
/// # Safety
/// `f` is of the program mapped at `base`, of which nothing runs yet, and `ours` has the function's signature.
unsafe fn before(base: usize, f: &Function, ours: usize, original: &AtomicUsize, what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }.map_err(|e| format!("{what} at +{:#x}: {e}", f.rva))
}

/// As [`before`], and also where a mod was there first: then ours comes before the mod's, and `original` is the mod's.
///
/// # Safety
/// As for [`before`].
unsafe fn in_front(base: usize, f: &Function, ours: usize, original: &AtomicUsize, what: &str) -> Result<(), String> {
    // SAFETY: by contract; a jump that is a function's first instruction leads to code.
    unsafe {
        let Err(why) = before(base, f, ours, original, what) else { return Ok(()) };
        let Some(place) = leads_through(base + f.rva) else { return Err(why) };
        let theirs = (place as *const usize).read_unaligned();
        original.store(theirs, Release);
        larp_loader::patch(place, &theirs.to_le_bytes(), &ours.to_le_bytes()).map_err(|e| format!("{what} at +{:#x}: {e}", f.rva))?;
        tracing::info!("photo studio: {what} at +{:#x}: a mod was there first, and is asked after us", f.rva);
        Ok(())
    }
}

/// Where the address lies that a function changed by a mod goes to: `jmp [address]`, at once or after a `jmp` to it.
///
/// # Safety
/// `function` is code.
unsafe fn leads_through(function: usize) -> Option<usize> {
    // SAFETY: by contract, and what a jump leads to is code too.
    unsafe {
        let long = |at: usize| (at as *const i32).read_unaligned() as isize;
        let mut at = function;
        if (at as *const u8).read() == 0xE9 {
            at = (at + 5).wrapping_add_signed(long(at + 1));
        }
        ((at as *const [u8; 2]).read() == [0xFF, 0x25]).then(|| (at + 6).wrapping_add_signed(long(at + 2)))
    }
}

#[cfg(test)]
#[path = "front_tests.rs"]
mod tests;
