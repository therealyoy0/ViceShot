//! The photo studio's lamps where the world is nearly full.
//!
//! All of the studio's lamps hang on one thing nobody sees. The engine makes it with the first lamp (+0x2361D60 has +0x56B3110 do it), and does not
//! ask whether it got it: without it the lamp is in the menu, takes every setting, and gives no light. The engine refuses a new thing
//! (+0xBE1DF0) once nine of ten places for its kind are taken, for what stands in the streets shall not take the last ones. In a crowded place
//! they are taken: 5175 of 5750, which is the limit to the place, a minute after a lamp had been refused (28 Dec).
//!
//! The engine has a way past both this and the budget it asks: a flag of the same function. With it the function also leaves out to count the thing,
//! though it is counted when it goes. So that is done here, with the engine's own function and as it does it itself. Only for the thing the
//! studio's lamps hang on, only when it was refused, and only while there is room.
use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use larp_game::hooks::Function;

/// Makes what lamps hang on: where its handle goes, the place, the flags of where it is, the lamps.
const HANGS: (usize, &[u8]) = (0x56B_3110, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53]);
/// Makes a thing out of its plan, or nothing: [`CREATES`] and then [`FINISHES`].
const MAKES: (usize, &[u8]) = (0x34_3680, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20]);

/// What it does that with, by itself: the plan and whether it must be; the budget's counts and what is counted; the thing and its plan.
const CREATES: (usize, &[u8]) = (0xBE_1DF0, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x98, 0, 0, 0]);
const COUNTS: (usize, &[u8]) = (0xEC_ECE0, &[0x56, 0x57, 0x55, 0x53, 0x8B, 0x42, 0x08, 0x44, 0x0F, 0xB7, 0x0A, 0x48, 0x8B, 0x79, 0x08]);
const FINISHES: (usize, &[u8]) = (0xBA_2920, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x8A, 0x82, 0x91, 0, 0, 0]);

/// Where the engine keeps the places it hands out: those of the kind that is full first, and those of all things.
const PLACES: [usize; 2] = [0xAAD_4590, 0xABB_E2E8];
/// How many there are, and how many are taken.
const ALL: usize = 0xC;
const TAKEN: usize = 0x10;
/// So many stay free whatever happens: the engine stops the game when it finds none.
const STAY: u32 = 128;

/// Where the engine keeps its budget, and the counts in it.
const BUDGET: usize = 0xAB5_6E30;
const ITS_COUNTS: usize = 0x1540;

/// In a plan: how it comes to be, the numbers of two models (all ones: none), and its kind.
const HOW: usize = 0x40;
const MODEL: usize = 0x44;
const KIND: usize = 0x8C;
const NONE: u32 = 0x3F_FFFF;

type Hangs = extern "system" fn(usize, usize, u32, usize) -> usize;
type Makes = extern "system" fn(usize) -> usize;
type Creates = extern "system" fn(usize, u32) -> usize;
type Counts = extern "system" fn(usize, &Counted);
type Finishes = extern "system" fn(usize, usize);

static ENGINES_HANGS: AtomicUsize = AtomicUsize::new(0);
static ENGINES_MAKES: AtomicUsize = AtomicUsize::new(0);
static ENGINE: OnceLock<Engine> = OnceLock::new();

thread_local! {
    /// This thread makes what the studio's lamps hang on.
    static NOW: Cell<bool> = const { Cell::new(false) };
}

struct Engine {
    creates: Creates,
    counts: Counts,
    finishes: Finishes,
    places: [usize; 2],
    budget: usize,
}

/// One thing more, as the engine tells its budget.
#[repr(C)]
#[derive(Debug, PartialEq)]
struct Counted {
    kind: u16,
    _a: u16,
    zero: u32,
    more: i32,
    usual: u32,
    has_model: u8,
    not_placed: u8,
    _b: [u8; 2],
    none: u32,
}

extern "system" fn hangs(handle: usize, place: usize, flags: u32, lamps: usize) -> usize {
    // SAFETY: the engine's own, put there before anything runs.
    let engine: Hangs = unsafe { std::mem::transmute(ENGINES_HANGS.load(Relaxed)) };
    let before = NOW.replace(super::photo_studio::open());
    let made = engine(handle, place, flags, lamps);
    NOW.set(before);
    made
}

extern "system" fn makes(plan: usize) -> usize {
    // SAFETY: as above.
    let engine: Makes = unsafe { std::mem::transmute(ENGINES_MAKES.load(Relaxed)) };
    let made = engine(plan);
    match ENGINE.get() {
        // SAFETY: the engine asks for this plan, and has not made anything of it.
        Some(engine) if made == 0 && NOW.get() => unsafe { all_the_same(engine, plan) },
        _ => made,
    }
}

/// # Safety
/// `plan` is one of the engine's that it just refused, on the thread that asked.
unsafe fn all_the_same(engine: &Engine, plan: usize) -> usize {
    // SAFETY: the engine's own objects, there from its beginning.
    let free = engine.places.map(|kept| unsafe { free(kept) });
    if free.iter().any(|&n| n <= STAY) {
        tracing::warn!(?free, "photo studio: there is no room for a lamp");
        return 0;
    }
    let thing = (engine.creates)(plan, 1);
    if thing == 0 {
        tracing::warn!("photo studio: the engine cannot make what a lamp hangs on");
        return 0;
    }
    // SAFETY: by contract; the budget is there as long as the engine is.
    unsafe {
        (engine.counts)((engine.budget as *const usize).read() + ITS_COUNTS, &counted(plan));
    }
    (engine.finishes)(thing, plan);
    tracing::info!(?free, "photo studio: the world was full for a lamp; it has its place all the same");
    thing
}

/// # Safety
/// The engine keeps the address of some of its places, or nothing, at `kept`.
unsafe fn free(kept: usize) -> u32 {
    // SAFETY: by contract.
    unsafe {
        match (kept as *const usize).read_volatile() {
            0 => 0,
            places => ((places + ALL) as *const u32).read_volatile().saturating_sub(((places + TAKEN) as *const u32).read_volatile()),
        }
    }
}

/// # Safety
/// `plan` is one.
unsafe fn counted(plan: usize) -> Counted {
    // SAFETY: by contract.
    let (kind, how, model) = unsafe { (((plan + KIND) as *const u16).read(), ((plan + HOW) as *const u8).read(), ((plan + MODEL) as *const u32).read()) };
    Counted { kind, _a: 0, zero: 0, more: 1, usual: 0x100, has_model: u8::from(model & NONE != NONE), not_placed: u8::from(how != 2), _b: [0; 2], none: NONE }
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    // SAFETY: all of it lies in the mapped program.
    let same = |(rva, code): (usize, &[u8])| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } == code;
    if ![CREATES, COUNTS, FINISHES].into_iter().all(same) {
        tracing::warn!("photo studio: the engine makes things in another way; its lamps stay as they are");
        return;
    }
    // SAFETY: the functions are the ones that were read, by the comparison above.
    let _ = unsafe {
        ENGINE.set(Engine {
            creates: std::mem::transmute::<usize, Creates>(base + CREATES.0),
            counts: std::mem::transmute::<usize, Counts>(base + COUNTS.0),
            finishes: std::mem::transmute::<usize, Finishes>(base + FINISHES.0),
            places: PLACES.map(|rva| base + rva),
            budget: base + BUDGET,
        })
    };
    let at = |(rva, entry)| Function { rva, entry, rip_relative: &[] };
    // SAFETY: by contract; the signatures are read in the engine's code.
    let there = unsafe {
        super::in_front(base, &at(MAKES), makes as *const () as usize, &ENGINES_MAKES, "a thing")
            // (The last: without it nothing is ever made that was refused.)
            .and_then(|()| super::in_front(base, &at(HANGS), hangs as *const () as usize, &ENGINES_HANGS, "what lamps hang on"))
    };
    if let Err(why) = there {
        tracing::warn!("photo studio: its lamps stay as they are: {why}");
    }
}

#[cfg(test)]
#[path = "photo_lamps/tests.rs"]
mod tests;
