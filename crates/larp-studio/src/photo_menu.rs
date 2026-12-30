//! Settings of ours in the photo studio's own menu, and its settings in a better order.
//!
//! The menu is a script of the game's (`gamemodes`). When the game has made that from its file, and before it runs, some of its functions are put together
//! anew where they lie ([`recipe`]): each of the game's own settings keeps its code and only moves to another tab, and a few instructions of ours go
//! between them. If a single byte of what is changed is not as it was when the recipe was made, the script stays as it is.
//!
//! The script reaches us through a command it has anyway, the one that says that the studio is open; the game never gives it arguments. What it
//! shows of ours has texts of ours, with numbers the game does not use.
//!
//! `LARP_PHOTO_MENU=0`: the menu stays the game's.
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering::*};

use larp_game::hooks::Function;
use windows::Win32::System::Memory::*;

mod recipe;
use recipe::{FIRST_TEXT, ORIGINAL, PIECES, RESULT, SCRIPT_BYTES, SEVERAL, TEXTS, TRANSLATED};

/// A part of the script as it is to be.
enum Piece {
    /// To where, from where in the script as it was, how many bytes.
    Theirs(u32, u32, u32),
    /// To where, what.
    Ours(u32, &'static [u8]),
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// The script's number of our first setting; the others follow.
const FIRST: i32 = 100;
const SETTINGS: usize = 24;
/// What they are when the studio opens, and the most they can be: a hundred, or the last one of several ([`SEVERAL`]).
const BEGINS: [i32; SETTINGS] = [0, 100, 0, 0, 0, 0, 0, 50, 50, 0, 0, 70, 0, 0, 0, 60, 0, 0, 0, 0, 0, 0, 50, 0];
const MOST: [i32; SETTINGS] = {
    let (mut most, mut i) = ([100; SETTINGS], 0);
    while i < SEVERAL.len() {
        most[SEVERAL[i].0] = SEVERAL[i].2 as i32 - 1;
        i += 1;
    }
    most
};
/// How wide the picture stays between the bars, for its height.
const BARS: [f32; 5] = [0.0, 1.85, 2.0, 2.39, 2.76];
/// How far a wheel turns at most while the picture is taken (radians): with five spokes nothing of them is left.
pub(crate) const TURN: f32 = 1.75;
/// For how long the picture is taken at most, for what the car goes past (seconds): on a road one would take half of that, for a car that stays sharp.
const TAKEN: f32 = 0.05;
/// Which of our settings has them turn.
const SPIN: usize = 19;
/// Which says what a photo is written as. Vodka writes them, as PNG and nothing else: the first of the three it stays.
const FILE: usize = 20;
/// Which has the world go past the car, as fast as that goes.
const RUSH: usize = 21;
/// Which makes the car brighter or darker: half of all leaves it as it is, and the whole is this many times twice as bright.
const LIGHT: usize = 22;
const STOPS: f32 = 2.0;
/// Which says that the camera goes where the player wants. It is no part of the picture.
const FREE: usize = 23;

static VALUES: [AtomicI32; SETTINGS] = [const { AtomicI32::new(0) }; SETTINGS];

fn place(number: i32) -> Option<usize> {
    usize::try_from(number.checked_sub(FIRST)?).ok().filter(|&i| i < SETTINGS)
}

fn begin_anew() {
    for (i, (value, begins)) in VALUES.iter().zip(BEGINS).enumerate() {
        if i != FILE {
            value.store(begins, Relaxed);
        }
    }
}

/// What the player set, for the picture that is drawn: parts of one, but for those that are one of several.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub(crate) mood: u32,
    pub(crate) mood_strength: f32,
    pub(crate) clarity: f32,
    pub(crate) vibrance: f32,
    pub(crate) fade: f32,
    pub(crate) halo: f32,
    pub(crate) blur: u32,
    pub(crate) blur_strength: f32,
    /// Where the sharp band lies, from the picture's top.
    pub(crate) level: f32,
    /// Black and white, behind which glass; and which colours for the dark and the light.
    pub(crate) mono: u32,
    pub(crate) tones: u32,
    pub(crate) tones_strength: f32,
    /// Lights drawn out to both sides.
    pub(crate) streaks: f32,
    pub(crate) streak_colour: u32,
    /// Light from beside the lens: from where.
    pub(crate) leak: u32,
    pub(crate) leak_strength: f32,
    /// The shape of a blurred light.
    pub(crate) bokeh: u32,
    /// As [`BARS`].
    pub(crate) bars: f32,
    pub(crate) tape: f32,
    /// How far the wheels turn, in radians.
    pub(crate) spin: f32,
    /// For how long the picture is taken, in seconds, for what the car goes past.
    pub(crate) rush: f32,
    /// How many times twice as bright the car is, or half, below nought.
    pub(crate) light: f32,
}

impl Look {
    fn of(values: [i32; SETTINGS]) -> Look {
        let part = |i: usize| values[i].clamp(0, 100) as f32 / 100.0;
        Look {
            mood: values[0].max(0) as u32,
            mood_strength: part(1),
            clarity: part(2),
            vibrance: part(3),
            fade: part(4),
            halo: part(5),
            blur: values[6].max(0) as u32,
            blur_strength: part(7),
            level: 1.0 - part(8),
            mono: values[9].max(0) as u32,
            tones: values[10].max(0) as u32,
            tones_strength: part(11),
            streaks: part(12),
            streak_colour: values[13].max(0) as u32,
            leak: values[14].max(0) as u32,
            leak_strength: part(15),
            bokeh: values[16].max(0) as u32,
            bars: BARS[(values[17].max(0) as usize).min(BARS.len() - 1)],
            tape: part(18),
            spin: TURN * part(SPIN),
            rush: TAKEN * part(RUSH),
            light: STOPS * (2.0 * part(LIGHT) - 1.0),
        }
    }

    /// Whether it changes anything.
    fn does(&self) -> bool {
        let colours = (self.mood > 0 && self.mood_strength > 0.0) || self.mono > 0 || (self.tones > 0 && self.tones_strength > 0.0);
        let light = self.vibrance > 0.0 || self.fade > 0.0 || (self.leak > 0 && self.leak_strength > 0.0);
        colours || light || self.bars > 0.0 || self.tape > 0.0 || self.asks_for_the_car() || self.looks_around()
    }

    /// Whether it takes to know where the car is, and the scene's depth.
    pub(crate) fn asks_for_the_car(&self) -> bool {
        self.spin > 0.0 || self.rush > 0.0 || self.light != 0.0
    }

    /// Whether a texel's neighbours matter for it.
    pub(crate) fn looks_around(&self) -> bool {
        self.clarity > 0.0 || self.halo > 0.0 || self.streaks > 0.0 || (self.blur > 0 && self.blur_strength > 0.0)
    }
}

/// While the studio is open, and only if there is something to do.
pub(crate) fn look() -> Option<Look> {
    if !super::photo_studio::open() {
        return None;
    }
    Some(Look::of(std::array::from_fn(|i| VALUES[i].load(Relaxed)))).filter(Look::does)
}

/// Whether the camera goes where the player wants.
pub(super) fn free() -> bool {
    VALUES[FREE].load(Relaxed) != 0
}

/// So many frames without the studio, and it was closed for good. (The menu asks for our values whenever it makes its tabs.)
const CLOSED: u32 = 60;

/// Once for each frame.
pub(super) fn turn(open: bool) {
    static WITHOUT: AtomicU32 = AtomicU32::new(0);
    static SAID: AtomicBool = AtomicBool::new(false);
    if open {
        WITHOUT.store(0, Relaxed);
        if !SAID.swap(true, Relaxed) && !OURS_NOW.load(Relaxed) {
            tracing::warn!("photo studio: it is open with the game's own menu");
        }
    } else if WITHOUT.load(Relaxed) < CLOSED && WITHOUT.fetch_add(1, Relaxed) + 1 == CLOSED {
        begin_anew();
        super::wheels::forget();
    }
}

// ---------------------------------------------------------------------------
// What the script says and asks
// ---------------------------------------------------------------------------

/// A command, as the script's machine gives it to the engine.
#[repr(C)]
pub(super) struct Call {
    pub(super) given: *const u64,
    /// Nought if nothing is to come back.
    pub(super) back: *mut u64,
    pub(super) gives: u32,
    pub(super) wants: u32,
}

/// `GRAPHICS::_SET_PHOTO_MODE_ACTIVE_THIS_FRAME`.
const COMMAND: (usize, &[u8]) = (0x3C1_5AD0, &[0x56, 0x48, 0x83, 0xEC, 0x20]);
static ENGINES_COMMAND: AtomicUsize = AtomicUsize::new(0);

extern "system" fn command(call: *mut Call) {
    // SAFETY: the script's machine says how many it gives and wants, and has room for them.
    unsafe {
        let c = &*call;
        let given = |i: usize| c.given.add(i).read() as i32;
        match (c.gives, c.wants) {
            (1, 1) => c.back.write(u64::from(value(given(0)) as u32)),
            (2, 0) => set(given(0), given(1)),
            (3, 1) => c.back.write(u64::from(name(given(0), given(1)))),
            _ => {
                // (With a picture taken, and when the studio opens: not every frame, for all its name.)
                let engine: extern "system" fn(*mut Call) = std::mem::transmute(ENGINES_COMMAND.load(Acquire));
                return engine(call);
            }
        }
        super::free_camera::the_menu_is_there();
        if Look::of(std::array::from_fn(|i| VALUES[i].load(Relaxed))).asks_for_the_car() {
            super::wheels::look();
        }
    }
}

fn value(number: i32) -> i32 {
    place(number).map_or(0, |i| VALUES[i].load(Relaxed))
}

fn set(number: i32, value: i32) {
    if let Some(i) = place(number).filter(|&i| i != FILE) {
        VALUES[i].store(value.clamp(0, MOST[i]), Relaxed);
    }
}

/// The text for one of several (nought: none).
fn name(number: i32, which: i32) -> u32 {
    let Some(&(_, first, many)) = place(number).and_then(|i| SEVERAL.iter().find(|several| several.0 == i)) else { return 0 };
    u32::try_from(which).ok().filter(|&n| n < many).map_or(0, |n| FIRST_TEXT + first + n)
}

// ---------------------------------------------------------------------------
// The texts
// ---------------------------------------------------------------------------

/// A plain text of the engine's: its functions, and the words.
#[repr(C)]
struct Text {
    functions: usize,
    words: *const c_char,
}

// SAFETY: the words are the program's own and never change.
unsafe impl Send for Text {}
// SAFETY: as above.
unsafe impl Sync for Text {}

static OURS: OnceLock<Vec<Text>> = OnceLock::new();

/// Our texts in a language with this name ("fr-FR"): English where there is no translation.
fn texts(language: &str) -> &'static [&'static CStr] {
    let first = language.split(['-', '_']).next().unwrap_or_default();
    TRANSLATED.iter().find(|(name, _)| first.eq_ignore_ascii_case(name)).map_or(TEXTS, |(_, texts)| texts)
}

/// The functions of a plain text, and the engine's function that makes an empty one: it says where they lie.
const PLAIN: usize = 0x650_1A20;
const MAKES: (usize, &[u8]) =
    (0x594_6C40, &[0x48, 0x89, 0xC8, 0x48, 0x8D, 0x15, 0xD6, 0xAD, 0xBB, 0, 0x48, 0x89, 0x10, 0x48, 0xC7, 0x40, 0x08, 0, 0, 0, 0, 0xC3]);

/// The engine looks for the text with a number in one set of them.
const FINDS: usize = 0x375_8400;
/// The two calls of it there are, in the function that goes through all sets. Those are ours, and neither function: mods want to find the first bytes
/// of both as they were, and may come after us.
const ASK_IT: [(usize, [u8; 5]); 2] = [(0x375_81FA, [0xE8, 0x01, 0x02, 0, 0]), (0x375_8283, [0xE8, 0x78, 0x01, 0, 0])];
static ENGINES_FINDS: AtomicUsize = AtomicUsize::new(0);

extern "system" fn finds(many: u32, set: usize, number: u32) -> usize {
    if let Some(text) = ours(number) {
        return text;
    }
    // SAFETY: the engine's function, with its own arguments.
    unsafe {
        let engine: extern "system" fn(u32, usize, u32) -> usize = std::mem::transmute(ENGINES_FINDS.load(Acquire));
        engine(many, set, number)
    }
}

fn ours(number: u32) -> Option<usize> {
    let i = number.checked_sub(FIRST_TEXT)? as usize;
    Some(&raw const *OURS.get()?.get(i)? as usize)
}

// ---------------------------------------------------------------------------
// The script
// ---------------------------------------------------------------------------

/// `gamemodes`.
const NUMBER: u32 = 0x17CA_1D94;
/// Of a script: its number, its code, and how long that is.
const ITS_NUMBER: usize = 0x10;
const CODE: usize = 0xE8;
const LONG: usize = 0xF8;

/// Makes a script of what was read from the disk, where it lies: every script goes through it once, before anything of it runs. (The list at
/// +0xAB76980 has only those that were asked for by name. This one, which others are made of, is never in it.)
const MAKES_ONE: (usize, &[u8]) = (0x3E0_91C0, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28]);
static ENGINES_MAKES_ONE: AtomicUsize = AtomicUsize::new(0);

extern "system" fn makes_one(place: usize, places: usize) -> usize {
    // SAFETY: the engine's function; then the script it has made, which nobody else has yet.
    unsafe {
        let engine: extern "system" fn(usize, usize) -> usize = std::mem::transmute(ENGINES_MAKES_ONE.load(Acquire));
        let script = engine(place, places);
        made(script);
        script
    }
}

/// Whether the menu is ours, for the journal.
static OURS_NOW: AtomicBool = AtomicBool::new(false);

/// # Safety
/// `script` is one of the engine's scripts, and nothing of it runs yet.
unsafe fn made(script: usize) {
    // SAFETY: by contract.
    unsafe {
        if script == 0 || ((script + ITS_NUMBER) as *const u32).read() != NUMBER {
            return;
        }
        let changed = change(script);
        OURS_NOW.store(changed.is_ok(), Relaxed);
        match changed {
            Ok(()) => tracing::info!("photo studio: its menu has our order and settings"),
            Err(why) => tracing::warn!("photo studio: its menu stays the game's: {why}"),
        }
    }
}

/// # Safety
/// `script` is one of the engine's scripts.
unsafe fn code(script: usize) -> Result<&'static [u8], String> {
    // SAFETY: by contract; nobody writes there but us.
    unsafe {
        let number = ((script + ITS_NUMBER) as *const u32).read();
        let long = ((script + LONG) as *const u32).read() as usize;
        let code = ((script + CODE) as *const usize).read();
        if number != NUMBER || long != SCRIPT_BYTES || code == 0 {
            return Err(format!("another script: number {number:#x}, {long} bytes"));
        }
        Ok(std::slice::from_raw_parts(code as *const u8, long))
    }
}

/// # Safety
/// As for [`code`], and it does not run now what the recipe changes.
unsafe fn change(script: usize) -> Result<(), String> {
    // SAFETY: by contract.
    let code = unsafe { code(script) }?;
    // (The engine can make one anew from its own memory, for another place there.)
    if ORIGINAL.iter().zip(RESULT).all(|(part, &is)| hash(within(code, part)) == is) {
        return Ok(());
    }
    let new = put_together(code)?;
    let old: Vec<Vec<u8>> = ORIGINAL.iter().map(|part| within(code, part).to_vec()).collect();
    let first = code.as_ptr() as usize;
    // SAFETY: the script's own bytes, which are compared once more.
    let write = |i: usize, from: &[u8], to: &[u8]| unsafe { write_over(first + ORIGINAL[i].0 as usize, from, to) };
    for i in 0..ORIGINAL.len() {
        if let Err(e) = write(i, &old[i], &new[i]) {
            // What was changed becomes the game's again, for a half is worse than nothing.
            for i in 0..i {
                let _ = write(i, &new[i], &old[i]);
            }
            return Err(format!("+{:#x}: {e}", ORIGINAL[i].0));
        }
    }
    Ok(())
}

/// Writes `to` over the bytes `from` at `place`. (They are the title's data: its memory can be read and written, but no program of its own runs there,
/// and Windows does not let it become such.)
///
/// # Safety
/// As many bytes at `place` as each has, which nobody else reads or writes now.
unsafe fn write_over(place: usize, from: &[u8], to: &[u8]) -> Result<(), String> {
    assert_eq!(from.len(), to.len());
    // SAFETY: by contract; pages that may only be read become writable for the time of it.
    unsafe {
        if std::slice::from_raw_parts(place as *const u8, from.len()) != from {
            return Err("it is not what was there".into());
        }
        let mut before = PAGE_PROTECTION_FLAGS::default();
        let writable = can_be_written(place, from.len());
        if !writable {
            VirtualProtect(place as *const _, from.len(), PAGE_READWRITE, &mut before).map_err(|e| format!("it cannot be written: {e}"))?;
        }
        std::ptr::copy_nonoverlapping(to.as_ptr(), place as *mut u8, to.len());
        if !writable {
            let mut ours = PAGE_PROTECTION_FLAGS::default();
            VirtualProtect(place as *const _, from.len(), before, &mut ours).map_err(|e| format!("it stays writable: {e}"))?;
        }
        Ok(())
    }
}

fn can_be_written(place: usize, long: usize) -> bool {
    const WRITTEN: u32 = PAGE_READWRITE.0 | PAGE_WRITECOPY.0 | PAGE_EXECUTE_READWRITE.0 | PAGE_EXECUTE_WRITECOPY.0;
    let mut at = place;
    while at < place + long {
        let mut about = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a question about an address, answered into a struct of its size.
        let known = unsafe { VirtualQuery(Some(at as *const _), &mut about, size_of::<MEMORY_BASIC_INFORMATION>()) };
        if known == 0 || about.State != MEM_COMMIT || about.Protect.0 & WRITTEN == 0 || about.Protect.0 & PAGE_GUARD.0 != 0 {
            return false;
        }
        at = about.BaseAddress as usize + about.RegionSize;
    }
    true
}

fn within<'a>(code: &'a [u8], &(at, long, _): &(u32, u32, u64)) -> &'a [u8] {
    &code[at as usize..(at + long) as usize]
}

/// What the parts of [`ORIGINAL`] become, for a script that is as it was.
fn put_together(code: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if let Some(part) = ORIGINAL.iter().find(|part| hash(within(code, part)) != part.2) {
        return Err(format!("+{:#x}: this is not what it was made for (another mod, or another version of the game)", part.0));
    }
    let mut parts: Vec<Vec<u8>> = ORIGINAL.iter().map(|part| within(code, part).to_vec()).collect();
    for piece in PIECES {
        let (to, bytes) = match *piece {
            Piece::Theirs(to, from, long) => (to, &code[from as usize..(from + long) as usize]),
            Piece::Ours(to, bytes) => (to, bytes),
        };
        let into = ORIGINAL.iter().position(|&(at, long, _)| at <= to && to as usize + bytes.len() <= (at + long) as usize);
        let i = into.ok_or_else(|| format!("+{to:#x}: outside of what is changed"))?;
        let at = (to - ORIGINAL[i].0) as usize;
        parts[i][at..at + bytes.len()].copy_from_slice(bytes);
    }
    match parts.iter().zip(RESULT).position(|(part, &is)| hash(part) != is) {
        Some(i) => Err(format!("+{:#x}: it does not become what it should", ORIGINAL[i].0)),
        None => Ok(parts),
    }
}

/// FNV-1a.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, language: &str) {
    begin_anew();
    let off = std::env::var("LARP_PHOTO_MENU").is_ok_and(|v| v.trim() == "0");
    // A Vodka that has a ViceShot of its own comes after us, and would take the menu from us: it is told to leave it.
    // SAFETY: Windows's own copy of them, which every thread may change and read.
    let _ = unsafe { windows::Win32::System::Environment::SetEnvironmentVariableW(windows::core::w!("LARP_PHOTO_MENU"), windows::core::w!("0")) };
    if off {
        tracing::info!("photo studio: its menu stays the game's (LARP_PHOTO_MENU=0)");
        return;
    }
    // SAFETY: it lies in the mapped program.
    if unsafe { std::slice::from_raw_parts((base + MAKES.0) as *const u8, MAKES.1.len()) } != MAKES.1 {
        tracing::warn!("photo studio: the engine's texts are others; its menu stays the game's");
        return;
    }
    tracing::info!("photo studio: our texts for {language}, {}", if texts(language) == TEXTS { "in English" } else { "translated" });
    let _ = OURS.set(texts(language).iter().map(|words| Text { functions: base + PLAIN, words: words.as_ptr() }).collect());
    let at = |(rva, entry)| Function { rva, entry, rip_relative: &[] };
    // SAFETY: by contract; the signatures are read in the engine's code.
    let there = unsafe {
        super::in_front(base, &at(COMMAND), command as *const () as usize, &ENGINES_COMMAND, "the photo studio's command")
            .and_then(|()| {
                ENGINES_FINDS.store(base + FINDS, Release);
                ASK_IT.iter().try_for_each(|(rva, call)| {
                    larp_loader::call_site(base + rva, call, finds as *const () as usize).map_err(|e| format!("a text at +{rva:#x}: {e}"))
                })
            })
            // (The last: without it the script stays as it is, and nobody asks for what is ours.)
            .and_then(|()| super::in_front(base, &at(MAKES_ONE), makes_one as *const () as usize, &ENGINES_MAKES_ONE, "a script"))
    };
    if let Err(why) = there {
        tracing::warn!("photo studio: its menu stays the game's: {why}");
    }
}

#[cfg(test)]
#[path = "photo_menu/tests.rs"]
mod tests;
