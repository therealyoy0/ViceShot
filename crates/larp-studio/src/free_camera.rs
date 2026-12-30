//! A camera that goes where the player wants: "Free Camera" in the studio's menu, off at first.
//!
//! The engine keeps the studio's camera near the character and lets it move a little. Its update runs as ever; then, once the player has moved a stick with
//! the setting on, where the camera is, which way it looks and how wide become ours, and the next update of the engine's begins from its own again. So the
//! game's camera is back as soon as the setting is off. While the engine holds the camera still (a light of the studio's is moved with the same sticks),
//! ours stays where it is.
//!
//! Where the engine keeps what, and how the camera feels in the hand, are from Free Camera Photo Studio by its contributors,
//! <https://github.com/HTTPJXRDN/GTA-VI-Free-Camera-Photo-Studio>, under the MIT license (`FREE-CAMERA-LICENSE.txt`).
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use larp_game::hooks::Function;

use crate::{photo_menu, photo_studio};

// ---------------------------------------------------------------------------
// Where it is and how it moves
// ---------------------------------------------------------------------------

type Vector = [f64; 3];

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The first so many times, and the second so many times.
fn mix(a: Vector, much: f64, b: Vector, and: f64) -> Vector {
    std::array::from_fn(|i| a[i] * much + b[i] * and)
}

/// Which way a camera looks. The world's third axis goes up.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Axes {
    right: Vector,
    forward: Vector,
    up: Vector,
}

impl Axes {
    /// Without leaning to a side: turned to the right from the world's second axis, then up.
    fn level(turned: f64, raised: f64) -> Axes {
        let ((st, ct), (sr, cr)) = (turned.sin_cos(), raised.sin_cos());
        Axes { right: [ct, -st, 0.0], forward: [st * cr, ct * cr, sr], up: [-st * sr, -ct * sr, cr] }
    }

    fn turned(&self) -> f64 {
        self.forward[0].atan2(self.forward[1])
    }

    fn raised(&self) -> f64 {
        self.forward[2].clamp(-1.0, 1.0).asin()
    }

    /// How far it leans to its left.
    fn leans(&self) -> f64 {
        let level = Axes::level(self.turned(), self.raised());
        dot(self.right, level.up).atan2(dot(self.right, level.right))
    }

    /// Whether they are three axes at all.
    fn are_axes(&self) -> bool {
        let Axes { right, forward, up } = *self;
        let near = |is: f64, should: f64| (is - should).abs() < 0.005;
        [right, forward, up].iter().all(|&a| near(dot(a, a), 1.0)) && near(dot(right, forward), 0.0) && near(dot(right, up), 0.0) && near(dot(forward, up), 0.0)
    }
}

/// What the player does: all from -1 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hand {
    /// To the right, forward, up.
    goes: Vector,
    turns: f64,
    raises: f64,
    nears: f64,
    leans: f64,
}

/// A stick or trigger that rests within `still`, and is finer near that.
fn eased(value: f32, still: f64) -> f64 {
    let value = if value.is_finite() { f64::from(value) } else { 0.0 };
    let much = ((value.abs() - still) / (1.0 - still)).clamp(0.0, 1.0);
    (much * (0.35 + 0.65 * much)).copysign(value)
}

/// Metres in a second: to a side, forward, up.
const GOES: Vector = [4.0, 6.0, 2.6];
/// Degrees in a second: turned, raised, leaned.
const TURNS: Vector = [90.0, 70.0, 34.0];
/// How fast it zooms, and how far: e times as near or wide for each.
const NEARS: f64 = 0.58;
const NEAR: (f64, f64) = (-1.2, 3.0);
/// What the engine draws with, in degrees.
const WIDE: (f64, f64) = (2.25, 110.0);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Free {
    at: Vector,
    turned: f64,
    raised: f64,
    /// More than the engine's.
    near: f64,
    leans: f64,
}

impl Free {
    fn from(at: Vector, axes: &Axes) -> Free {
        Free { at, turned: axes.turned(), raised: axes.raised(), near: 0.0, leans: 0.0 }
    }

    /// Moves it for so many seconds, and says which way it looks then. `fast`: of the fastest.
    fn moves(&mut self, engine: &Axes, hand: &Hand, seconds: f64, fast: f64) -> Axes {
        let around = |angle: f64, much: f64, degrees: f64| {
            let whole = std::f64::consts::TAU;
            (angle + much * degrees.to_radians() * seconds + whole / 2.0).rem_euclid(whole) - whole / 2.0
        };
        self.turned = around(self.turned, hand.turns, TURNS[0]);
        self.raised = around(self.raised, hand.raises, TURNS[1]);
        self.leans = around(self.leans, hand.leans, TURNS[2]);
        let level = Axes::level(self.turned, self.raised);
        let (s, c) = (self.leans + engine.leans()).sin_cos();
        let axes = Axes { right: mix(level.right, c, level.up, s), forward: level.forward, up: mix(level.up, c, level.right, -s) };
        // (Two sticks at once are no faster than one.)
        let far = seconds * fast / dot(hand.goes, hand.goes).sqrt().max(1.0);
        let along = mix(axes.right, hand.goes[0] * GOES[0], axes.forward, hand.goes[1] * GOES[1]);
        self.at = mix(self.at, 1.0, mix(along, 1.0, [0.0, 0.0, 1.0], hand.goes[2] * GOES[2]), far);
        self.near = (self.near + hand.nears * NEARS * seconds * fast).clamp(NEAR.0, NEAR.1);
        axes
    }

    /// How wide it sees, for how wide the engine's does.
    fn wide(&self, engine: f32) -> f32 {
        if self.near == 0.0 || !engine.is_finite() || engine <= 0.0 {
            return engine;
        }
        (f64::from(engine) * (-self.near).exp()).clamp(WIDE.0, WIDE.1) as f32
    }
}

/// A place in the world as the engine writes it: in a tile of the ground, and which.
const TILE: f64 = 32.0;

fn unpacked([x, y, z, tile]: [u32; 4]) -> Vector {
    let of = |bits: u32, tile: u32| f64::from(f32::from_bits(bits)) + f64::from(tile as u16 as i16) * TILE;
    [of(x, tile), of(y, tile >> 16), f64::from(f32::from_bits(z))]
}

/// Nothing for a place that is outside of all tiles, or none.
fn packed(at: Vector) -> Option<[u32; 4]> {
    let tile = |v: f64| Some((v / TILE).trunc()).filter(|t| (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(t));
    let (x, y) = (tile(at[0])?, tile(at[1])?);
    let within = |v: f64, tile: f64| ((v - tile * TILE) as f32).to_bits();
    let both = u32::from(x as i16 as u16) | u32::from(y as i16 as u16) << 16;
    at[2].is_finite().then(|| [within(at[0], x), within(at[1], y), (at[2] as f32).to_bits(), both])
}

// ---------------------------------------------------------------------------
// The pad's buttons
// ---------------------------------------------------------------------------

/// The buttons as the title is told of them.
pub(super) const Y: u32 = 0x20;
pub(super) const UP: u32 = 0x40;
pub(super) const DOWN: u32 = 0x80;
pub(super) const LEFT: u32 = 0x100;
pub(super) const RIGHT: u32 = 0x200;
const CROSS: u32 = UP | DOWN | LEFT | RIGHT;

/// Y lets the studio's interface disappear and come back, when it is let go. Without the interface the cross has nothing to do in the game, and is ours.
#[derive(Clone, Copy, Debug)]
struct Pad {
    down: bool,
    /// It was pressed while the camera was ours to move.
    counts: bool,
    hidden: Option<Instant>,
}

impl Pad {
    /// (A button that is down already was not pressed for this.)
    const NEW: Pad = Pad { down: true, counts: false, hidden: None };

    /// What the title is told, and what of the cross is ours.
    fn sees(&mut self, held: u32, still: bool, now: Instant) -> (u32, u32) {
        let down = held & Y != 0;
        if still {
            self.counts = false;
        } else if down && !self.down {
            self.counts = true;
        } else if !down && self.down && std::mem::take(&mut self.counts) {
            self.hidden = if self.hidden.is_some() { None } else { Some(now) };
        }
        self.down = down;
        if self.hidden.is_some() && !down && !still { (held & !CROSS, held & CROSS) } else { (held, 0) }
    }

    /// The menu asks for something of ours: it is there, whatever we believed. (Not at once: it may still finish something.)
    fn the_menu_is_there(&mut self, now: Instant) {
        if self.hidden.is_some_and(|since| now.saturating_duration_since(since) > Duration::from_secs(1)) {
            self.hidden = None;
        }
    }
}

static PAD: Mutex<Pad> = Mutex::new(Pad::NEW);
/// What of the cross is ours now.
static OF_THE_CROSS: AtomicU32 = AtomicU32::new(0);
/// Until when (milliseconds, [`clock`]) the camera is free, unless it is said again: it is each frame.
static UNTIL: AtomicU64 = AtomicU64::new(0);
const AGAIN: u64 = 250;
/// Whether the engine holds it still.
static STILL: AtomicBool = AtomicBool::new(false);

fn clock() -> u64 {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Whether [`buttons`] does anything now.
pub fn listens() -> bool {
    UNTIL.load(Relaxed) != 0
}

/// The buttons held, on their way to the title: what it is to see of them.
pub fn buttons(held: u32) -> u32 {
    let until = UNTIL.load(Relaxed);
    if until == 0 {
        return held;
    }
    let mut pad = PAD.lock().unwrap_or_else(|e| e.into_inner());
    if clock() > until {
        *pad = Pad::NEW;
        // (Unless it was said again meanwhile.)
        let _ = UNTIL.compare_exchange(until, 0, Relaxed, Relaxed);
        OF_THE_CROSS.store(0, Relaxed);
        return held;
    }
    let (theirs, ours) = pad.sees(held, STILL.load(Relaxed), Instant::now());
    OF_THE_CROSS.store(ours, Relaxed);
    theirs
}

pub(super) fn the_menu_is_there() {
    if UNTIL.load(Relaxed) != 0 {
        PAD.lock().unwrap_or_else(|e| e.into_inner()).the_menu_is_there(Instant::now());
    }
}

// ---------------------------------------------------------------------------
// The engine's camera
// ---------------------------------------------------------------------------

/// Of the studio's camera: which way it looks (three axes, of four numbers each), where it is, how wide it sees in degrees, and what it is to do.
const RIGHT_AXIS: usize = 0x20;
const FORWARD_AXIS: usize = 0x30;
const UP_AXIS: usize = 0x40;
const AT: usize = 0x50;
const SEES: usize = 0x70;
const DOES: usize = 0xC4;
/// Of the object that leads it: the menu's "Camera Speed", how many hold it still, and three bytes of flags, of which the first says that it leads.
const SPEED: usize = 0x3AC;
const HELD: usize = 0x430;
const ITS: usize = photo_studio::STATE + 1;
const GOES_BACK: usize = photo_studio::STATE + 2;
/// The camera is the player's.
const THE_PLAYERS: u8 = 4;
/// It begins anew: of the object, and of the camera.
const ANEW: u8 = 8;

/// The camera's update.
const UPDATES: (usize, &[u8]) =
    (0x322_2D50, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x30, 0x01, 0, 0]);
/// How far something of the player's is moved: what the script's `GET_CONTROL_NORMAL` does. Then the lock for it, and what opens that again.
const MOVED: (usize, &[u8]) = (0xA3_3560, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x89, 0xD6]);
const LOCKS: (usize, &[u8]) = (0x4B40, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28]);
const OPENS: (usize, &[u8]) = (0x4D9_DAB0, &[0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75, 0x2A]);
const LOCK: usize = 0xAAD_44E0;
/// Whose they are, for the script: the player's own, also in a menu.
const PLAYERS: i32 = 2;

/// The same that the studio's own script asks for: both sticks, and the triggers.
const TO_THE_SIDE: u32 = 0x4D8F_B4C1;
const BACK: u32 = 0xFDA8_3190;
const LOOKS_ASIDE: u32 = 0xA987_235F;
const LOOKS_DOWN: u32 = 0xD204_7988;
const LEFT_TRIGGER: u32 = 0x26E9_DC00;
const RIGHT_TRIGGER: u32 = 0x8CC9_CD42;
/// A stick that is pressed: the game's camera begins anew, and so does ours.
const BEGINS_ANEW: u32 = 0xA8F6_DE66;

const STICK: f64 = 0.12;
const TRIGGER: f64 = 0.04;

static BASE: AtomicUsize = AtomicUsize::new(0);
static ENGINES_UPDATES: AtomicUsize = AtomicUsize::new(0);

/// What is moved, of the sticks, the triggers and `cross`; and whether the camera is to begin anew.
fn hand(moved: impl Fn(u32) -> f32, cross: u32) -> (Hand, bool) {
    let stick = |which| eased(moved(which), STICK);
    let two = |more, less| f64::from(u8::from(cross & more != 0)) - f64::from(u8::from(cross & less != 0));
    let up = eased(moved(RIGHT_TRIGGER) - moved(LEFT_TRIGGER), TRIGGER);
    let hand = Hand {
        goes: [stick(TO_THE_SIDE), -stick(BACK), up],
        turns: stick(LOOKS_ASIDE),
        raises: -stick(LOOKS_DOWN),
        nears: two(UP, DOWN),
        leans: two(LEFT, RIGHT),
    };
    (hand, moved(BEGINS_ANEW) > 0.5)
}

/// Ours, while there is one.
#[derive(Default)]
struct Ours {
    /// The engine's, which is another each time the studio opens.
    of: usize,
    free: Option<Free>,
    before: Option<Instant>,
}

static OURS: Mutex<Ours> = Mutex::new(Ours { of: 0, free: None, before: None });

impl Ours {
    /// After an update of the engine's. `anew`: its camera begins anew with it.
    ///
    /// # Safety
    /// `camera` is the studio's camera, `object` leads it, and nobody else reads or writes them now.
    unsafe fn follows(&mut self, object: usize, camera: usize, anew: bool, hand: &Hand, now: Instant) {
        if self.of != camera {
            *self = Ours { of: camera, ..Ours::default() };
        }
        // SAFETY: by contract; numbers of four bytes, where they lie.
        let (axis, set_axis) = unsafe {
            (
                |at: usize| ((camera + at) as *const [f32; 3]).read().map(f64::from),
                |at: usize, axis: Vector| ((camera + at) as *mut [f32; 3]).write(axis.map(|n| n as f32)),
            )
        };
        // SAFETY: as above.
        let speed = unsafe { ((object + SPEED) as *const f32).read() };
        let seconds = self.before.replace(now).map_or(0.0, |before| now.saturating_duration_since(before).as_secs_f64().min(0.1));
        if anew {
            self.free = None;
            return;
        }
        let engine = Axes { right: axis(RIGHT_AXIS), forward: axis(FORWARD_AXIS), up: axis(UP_AXIS) };
        if !engine.are_axes() {
            return;
        }
        if self.free.is_none() && *hand != Hand::default() {
            // SAFETY: as above.
            let at = unpacked(unsafe { ((camera + AT) as *const [u32; 4]).read() });
            if packed(at).is_some() {
                self.free = Some(Free::from(at, &engine));
                tracing::info!("photo studio: the camera is free, from {at:.1?}");
            }
        }
        let Some(free) = &mut self.free else { return };
        let was = *free;
        let axes = free.moves(&engine, hand, seconds, if (0.0..=1.0).contains(&speed) { f64::from(speed) } else { 1.0 });
        let at = packed(free.at).or_else(|| {
            // (The world ends there.)
            free.at = was.at;
            packed(was.at)
        });
        let Some(at) = at else { return };
        set_axis(RIGHT_AXIS, axes.right);
        set_axis(FORWARD_AXIS, axes.forward);
        set_axis(UP_AXIS, axes.up);
        // SAFETY: as above.
        unsafe {
            ((camera + AT) as *mut [u32; 4]).write(at);
            let sees = (camera + SEES) as *mut f32;
            sees.write(free.wide(sees.read()));
        }
    }
}

extern "system" fn updates(camera: usize) {
    let base = BASE.load(Acquire);
    // SAFETY: the engine updates a camera of the studio's kind; what it leads it with is as it was compared.
    unsafe {
        let engine: extern "system" fn(usize) = std::mem::transmute(ENGINES_UPDATES.load(Acquire));
        let flags = |at: usize| (at as *const u8).read();
        let object = Some(base + photo_studio::KEPT)
            .filter(|_| photo_menu::free())
            .and_then(|kept| photo_studio::leads(kept, base + photo_studio::TABLE))
            .filter(|object| ((object + photo_studio::CAMERA) as *const usize).read() == camera && flags(object + ITS) & THE_PLAYERS != 0);
        let anew = object.is_some_and(|object| flags(object + GOES_BACK) & ANEW != 0 || flags(camera + DOES) & ANEW != 0);
        engine(camera);
        let Some(object) = object else {
            let was = std::mem::take(&mut *OURS.lock().unwrap_or_else(|e| e.into_inner()));
            if was.free.is_some() {
                tracing::info!("photo studio: the camera is the game's again");
            }
            UNTIL.fetch_min(1, Relaxed);
            return;
        };
        let still = ((object + HELD) as *const i32).read() > 0;
        STILL.store(still, Relaxed);
        UNTIL.store(clock() + AGAIN, Relaxed);
        // (With no lock of ours held: whoever has the engine's may come here.)
        let (hand, again) = if still { Default::default() } else { asks(base) };
        OURS.lock().unwrap_or_else(|e| e.into_inner()).follows(object, camera, anew || again, &hand, Instant::now());
    }
}

/// What the player does now, from the engine.
///
/// # Safety
/// The program at `base` is as it was compared, and it runs.
unsafe fn asks(base: usize) -> (Hand, bool) {
    // SAFETY: by contract; the script's own command does the same, with the same lock.
    unsafe {
        let moved: extern "system" fn(i32, u32) -> f32 = std::mem::transmute(base + MOVED.0);
        let [locks, opens]: [extern "system" fn(usize); 2] = [LOCKS.0, OPENS.0].map(|rva| std::mem::transmute::<usize, _>(base + rva));
        locks(base + LOCK);
        let hand = hand(|which| moved(PLAYERS, which), OF_THE_CROSS.load(Relaxed));
        opens(base + LOCK);
        hand
    }
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    // SAFETY: all of it lies in the mapped program. (A function a mod has changed is still that function.)
    let same = |(rva, code): (usize, &[u8])| unsafe {
        std::slice::from_raw_parts((base + rva) as *const u8, code.len()) == code || super::leads_through(base + rva).is_some()
    };
    let there = if [MOVED, LOCKS, OPENS].into_iter().all(same) {
        BASE.store(base, Release);
        let function = Function { rva: UPDATES.0, entry: UPDATES.1, rip_relative: &[] };
        // SAFETY: by contract; the signature is read in the engine's code.
        unsafe { super::in_front(base, &function, updates as *const () as usize, &ENGINES_UPDATES, "the studio's camera") }
    } else {
        Err("the engine's code is another".into())
    };
    if let Err(why) = there {
        tracing::warn!("photo studio: the camera stays the game's: {why}");
    }
}

#[cfg(test)]
#[path = "free_camera_tests.rs"]
mod tests;
