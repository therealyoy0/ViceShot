//! Where the wheels are of the car the player drove last, for the photo studio: it shows them as if they turned ([`crate::draw`]).
//!
//! The world stands still while the studio is open, so they are looked for whenever its script has to do with our settings
//! ([`super::photo_menu`]): the player moves the one for the wheels, or opens a tab. There, on the script's own thread, the engine's commands say
//! it, as they would tell the script. If one of these functions is not as it was, nobody asks and the wheels stand still.
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A wheel in the world: its middle, how far it reaches, the direction of its axle, how wide it is, and what is up for the car on the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Wheel {
    pub(crate) middle: [f32; 3],
    pub(crate) reach: f32,
    pub(crate) axle: [f32; 3],
    pub(crate) wide: f32,
    pub(crate) up: [f32; 3],
}

/// The room a car takes in the world: its middle, and how far it is from there to its right side, its front and its roof.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Body {
    pub(crate) middle: [f32; 3],
    pub(crate) to_side: [f32; 3],
    pub(crate) to_front: [f32; 3],
    pub(crate) to_roof: [f32; 3],
}

/// The car the player drove last.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Car {
    pub(crate) wheels: Vec<Wheel>,
    /// How it goes in the world, in metres a second. (It keeps that while the game is paused: 38 for a minute, 28 Dec.)
    pub(crate) goes: [f32; 3],
    pub(crate) body: Option<Body>,
}

/// The names of a car's wheels: the left and the right one in front, then behind.
const NAMES: [u32; 4] = [0xC563_2281, 0x07F7_A965, 0x6512_E1D6, 0x638B_E088];

/// The engine's functions, and how each begins.
type Known = (usize, &'static [u8]);
/// Commands (they get a [`super::photo_menu::Call`]): the car the player drove last; a part's number by its name; where a part is; how it is turned.
const LAST_CAR: Known = (0x450_1530, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00]);
const PART: Known = (0x3C0_9B00, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00]);
const PLACE: Known = (0x3C0_CCF0, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x83, 0x79, 0x10, 0x00]);
const TURNED: Known = (0x3C0_CD60, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x83, 0x79, 0x10, 0x00]);
/// How fast it goes in the world, in metres a second (a part's number, or all ones for the whole).
const GOES: Known = (0x3C0_AAB0, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x83, 0x79, 0x10, 0x00]);
/// Its model; the two ends of the box that lies in; where in the world a place of its is.
const MODEL: Known = (0x3C0_A460, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x83, 0x79, 0x10, 0x00]);
const ENDS: Known = (0x3E8_67B0, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x83, 0x79, 0x10, 0x00]);
const PLACED: Known = (0x3C0_BD10, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x50, 0x83, 0x79, 0x10, 0x00]);
/// The object behind what a script has of it, and how far the wheel with a name reaches.
const OBJECT: Known = (0x35_0170, &[0x56, 0x48, 0x83, 0xEC, 0x20]);
const REACH: Known = (0x1FF_FA40, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x85, 0xC9]);

/// What a car has of its wheels, by the car's number, and in that the one with a name. (The wheel it has on, not the one it was made with.)
const WHEELS_OF: Known = (0x515_D910, &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x04, 0x00, 0x75, 0x3A]);
const NAMED: Known = (0xB_C200, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xD6, 0xE8]);
/// Where the car has its number; there, how many wheels and where they are; in a wheel, how wide it is.
const NUMBER: usize = 0x9C;
const MANY: usize = 0x94;
const THEY: usize = 0x98;
const WIDE: usize = 0x1298;

static BASE: AtomicUsize = AtomicUsize::new(0);
static CAR: Mutex<Car> = Mutex::new(Car { wheels: Vec::new(), goes: [0.0; 3], body: None });
/// How many the log named last, and one.
static SAID: AtomicUsize = AtomicUsize::new(0);
/// How fast the car was when the log said it last, in tenths of a metre a second, and one.
static SAID_FAST: AtomicUsize = AtomicUsize::new(0);

fn held() -> MutexGuard<'static, Car> {
    CAR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// As it was when it was looked for last.
pub(crate) fn car() -> Car {
    held().clone()
}

/// Nobody asks for it now.
pub(super) fn forget() {
    *held() = Car::default();
}

/// # Safety
/// The script's thread, in a command of its.
pub(super) unsafe fn look() {
    #[cfg(test)]
    tests::LOOKED.fetch_add(1, Relaxed);
    let base = BASE.load(Relaxed);
    if base != 0 {
        // SAFETY: the caller's; the functions are as they were compared.
        let found = unsafe { of_last_car(base) };
        let many = found.as_ref().map_or(0, |car| car.wheels.len() + 1);
        if SAID.swap(many + 1, Relaxed) != many + 1 {
            tracing::info!("photo studio: the car driven last: {found:?}");
        }
        *held() = found.unwrap_or_default();
    }
}

/// # Safety
/// As [`look`], in the program at `base`.
unsafe fn of_last_car(base: usize) -> Option<Car> {
    // SAFETY: the engine's commands, with what each wants and room for what it gives.
    unsafe {
        let ask = |command: Known, given: &[u64], wants: u32| {
            let mut back = [0u64; 4];
            let mut call = super::photo_menu::Call { given: given.as_ptr(), back: back.as_mut_ptr(), gives: given.len() as u32, wants };
            let command: extern "system" fn(*mut super::photo_menu::Call) = std::mem::transmute(base + command.0);
            command(&mut call);
            back
        };
        let [car, car2, ..] = ask(LAST_CAR, &[], 2);
        if car == 0 {
            return None;
        }
        let object: extern "system" fn(*const [u64; 2]) -> usize = std::mem::transmute(base + OBJECT.0);
        let reach: extern "system" fn(usize, u32, *mut f32) -> bool = std::mem::transmute(base + REACH.0);
        let object = object(&[car, car2]);
        if object == 0 {
            return None;
        }
        let wheels_of: extern "system" fn(u32) -> usize = std::mem::transmute(base + WHEELS_OF.0);
        let named: extern "system" fn(u32, usize, u32) -> usize = std::mem::transmute(base + NAMED.0);
        let all = wheels_of(((object + NUMBER) as *const u32).read());
        let wide = |name: u32| {
            if all == 0 {
                return 0.0;
            }
            let wheel = named(((all + MANY) as *const u32).read(), ((all + THEY) as *const usize).read(), name);
            if wheel == 0 { 0.0 } else { ((wheel + WIDE) as *const f32).read() }
        };
        let vector = |b: [u64; 4]| [b[0] as u32, (b[0] >> 32) as u32, b[1] as u32].map(f32::from_bits);
        let goes = vector(ask(GOES, &[car, car2, u32::MAX.into()], 2));
        let fast = (goes.iter().map(|n| n * n).sum::<f32>().sqrt() * 10.0) as usize;
        if SAID_FAST.swap(fast + 1, Relaxed) != fast + 1 {
            tracing::info!("photo studio: the car driven last goes {goes:?} metres a second");
        }
        let found = NAMES.map(|name| {
            let part = ask(PART, &[car, car2, name.into()], 1)[0] as i32;
            let mut far = 0.0f32;
            if part < 0 || !reach(object, name, &mut far) {
                return None;
            }
            let part = part as u32 as u64;
            let (middle, turned) = (vector(ask(PLACE, &[car, car2, part], 2)), vector(ask(TURNED, &[car, car2, part, 0, 2], 2)));
            Some((middle, [far, wide(name)], turned))
        });
        // (It writes sixteen bytes to each, at places that are a multiple of that.)
        #[repr(align(16))]
        struct End([f32; 4]);
        let (mut least, mut most) = (End([0.0; 4]), End([0.0; 4]));
        let [model, ..] = ask(MODEL, &[car, car2], 1);
        ask(ENDS, &[model, &raw mut least as u64, &raw mut most as u64], 0);
        let placed = |[x, y, z]: [f32; 3]| {
            let place = [u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32, u64::from(z.to_bits())];
            vector(ask(PLACED, &[car, car2, place[0], place[1]], 2))
        };
        Some(Car { wheels: wheels(found), goes, body: body(least.0, most.0, placed) })
    }
}

/// What the engine says of a wheel: its middle, how far it reaches and how wide it is, how it is turned (about x, y and z, in radians).
type Said = ([f32; 3], [f32; 2], [f32; 3]);

/// The room it takes, from the two ends of its model's box and where in the world a place of its is. Nothing of a box no car has.
fn body(least: [f32; 4], most: [f32; 4], placed: impl Fn([f32; 3]) -> [f32; 3]) -> Option<Body> {
    let middle = [0, 1, 2].map(|n| 0.5 * (least[n] + most[n]));
    let half = [0, 1, 2].map(|n| 0.5 * (most[n] - least[n]));
    if !half.iter().all(|n| (0.1..40.0).contains(n)) {
        return None;
    }
    let is = placed(middle);
    let to = |axis: usize| {
        let mut end = middle;
        end[axis] += half[axis];
        let end = placed(end);
        [0, 1, 2].map(|n| end[n] - is[n])
    };
    let body = Body { middle: is, to_side: to(0), to_front: to(1), to_roof: to(2) };
    let as_long = |v: [f32; 3], long: f32| (v.iter().map(|n| n * n).sum::<f32>().sqrt() / long - 1.0).abs() < 0.05;
    (as_long(body.to_side, half[0]) && as_long(body.to_front, half[1]) && as_long(body.to_roof, half[2])).then_some(body)
}

/// The wheels from what the engine says of each.
///
/// The axle is one of a wheel's own three axes. Two wheels opposite each other show which: the one that leads to the other wheel, about.
fn wheels(found: [Option<Said>; 4]) -> Vec<Wheel> {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let up = up(&found);
    let one = |i: usize| {
        let (middle, [reach, wide], turned) = found[i]?;
        let axes = axes(turned);
        let across = found[i ^ 1].map(|(other, ..)| [0, 1, 2].map(|n| other[n] - middle[n]));
        let axle = match across {
            // (A wheel in front can be steered.)
            Some(to) => {
                let far = dot(to, to).sqrt();
                let along = |axis: &[f32; 3]| dot(*axis, to).abs() / far;
                axes.into_iter().filter(|a| along(a) > 0.6).max_by(|a, b| along(a).total_cmp(&along(b)))?
            }
            None => axes[0],
        };
        let sane = middle.iter().chain(&axle).all(|n| n.is_finite()) && (0.1..2.5).contains(&reach);
        // (Most are two thirds as wide as they reach.)
        let wide = if (0.1..2.5).contains(&(wide / reach)) { wide } else { 0.66 * reach };
        sane.then_some(Wheel { middle, reach, axle, wide, up })
    };
    (0..4).filter_map(one).collect()
}

/// What is up for a car on the ground: square to the plane its four wheels are in, or the world's own.
fn up(found: &[Option<Said>; 4]) -> [f32; 3] {
    let [Some((a, ..)), Some((b, ..)), Some((c, ..)), Some((d, ..))] = found else { return [0.0, 0.0, 1.0] };
    let across = [0, 1, 2].map(|n| b[n] + d[n] - a[n] - c[n]);
    let ahead = [0, 1, 2].map(|n| a[n] + b[n] - c[n] - d[n]);
    let up = [across[1] * ahead[2] - across[2] * ahead[1], across[2] * ahead[0] - across[0] * ahead[2], across[0] * ahead[1] - across[1] * ahead[0]];
    let long = up.iter().map(|n| n * n).sum::<f32>().sqrt();
    // (On its side or its roof the ground is still below.)
    if long > 1e-3 && up[2].abs() > 0.3 * long { up.map(|n| n / long * up[2].signum()) } else { [0.0, 0.0, 1.0] }
}

/// The three axes of what is turned so: about y first, then x, then z.
fn axes([x, y, z]: [f32; 3]) -> [[f32; 3]; 3] {
    let ((sx, cx), (sy, cy), (sz, cz)) = (x.sin_cos(), y.sin_cos(), z.sin_cos());
    [
        [cz * cy - sz * sx * sy, sz * cy + cz * sx * sy, -cx * sy],
        [-sz * cx, cz * cx, sx],
        [cz * sy + sz * sx * cy, sz * sy - cz * sx * cy, cx * cy],
    ]
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    // SAFETY: all of them lie in the mapped program.
    let same = |(rva, code): &Known| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } == *code;
    if [LAST_CAR, PART, PLACE, TURNED, GOES, MODEL, ENDS, PLACED, OBJECT, REACH, WHEELS_OF, NAMED].iter().all(same) {
        BASE.store(base, Relaxed);
    } else {
        tracing::warn!("photo studio: the engine's code for a car's parts is another; its wheels stand still");
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// How often they were looked for.
    pub(crate) static LOOKED: AtomicUsize = AtomicUsize::new(0);

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn the_axle_leads_to_the_other_wheel() {
        // A car that looks north-west, its front wheels steered, all of them turned somehow about their axles.
        let heading = std::f32::consts::FRAC_PI_4;
        let (right, ahead) = ([heading.cos(), heading.sin(), 0.0], [-heading.sin(), heading.cos(), 0.0]);
        let at = |r: f32, a: f32| [0, 1, 2].map(|n| 100.0 + r * right[n] + a * ahead[n]);
        let wheel = |r, a, steered: f32, spun: f32| Some((at(r, a), [0.35, 0.25], [spun, 0.0, heading + steered]));
        let all = [wheel(-0.8, 1.4, 0.3, 0.9), wheel(0.8, 1.4, 0.3, 0.9), wheel(-0.8, -1.4, 0.0, 1.5), wheel(0.8, -1.4, 0.0, 1.5)];
        let found = wheels(all);
        assert_eq!(found.len(), 4);
        for (i, w) in found.iter().enumerate() {
            let steered = heading + if i < 2 { 0.3 } else { 0.0 };
            assert!(close(w.axle, [steered.cos(), steered.sin(), 0.0]), "{i}: {w:?}");
            assert_eq!((w.middle, w.reach, w.wide), (all[i].unwrap().0, 0.35, 0.25));
            assert!(close(w.up, [0.0, 0.0, 1.0]), "{w:?}");
        }
        // Without the one opposite it is taken as a wheel is made.
        let alone = wheels([None, None, all[2], None]);
        assert!(close(alone[0].axle, right));
        // A wheel whose axes lead nowhere near the other one, one without a size, one that is nowhere.
        let odd = Some((at(-0.8, 1.4), [0.35, 0.25], [0.0, 0.0, heading + std::f32::consts::FRAC_PI_4]));
        assert!(wheels([odd, all[1], None, None]).iter().all(|w| w.middle == at(0.8, 1.4) || close(w.axle, axes(odd.unwrap().2)[0]) || close(w.axle, axes(odd.unwrap().2)[1])));
        assert!(wheels([None, None, Some((at(0.0, 0.0), [0.0, 0.25], [0.0; 3])), None]).is_empty());
        assert!(wheels([None, None, Some(([f32::NAN; 3], [0.3, 0.25], [0.0; 3])), None]).is_empty());
        assert!(wheels([None; 4]).is_empty());
        // One whose width is not known.
        assert_eq!(wheels([None, None, Some((at(0.0, 0.0), [0.5, 0.0], [0.0; 3])), None])[0].wide, 0.33);
    }

    #[test]
    fn a_car_takes_the_room_of_its_model_where_it_stands() {
        // It looks along the world's x axis, and its middle is ten centimetres before where the game has it.
        let placed = |[x, y, z]: [f32; 3]| [100.0 + y, 200.0 - x, 30.0 + z];
        let room = body([-1.0, -2.2, -0.5, 0.0], [1.0, 2.4, 0.7, 0.0], placed).unwrap();
        assert!(close(room.middle, [100.1, 200.0, 30.1]), "{room:?}");
        assert!([0, 1, 2].iter().all(|&n| (room.to_side[n] - [0.0, -1.0, 0.0][n]).abs() < 1e-3), "{room:?}");
        assert!([0, 1, 2].iter().all(|&n| (room.to_front[n] - [2.3, 0.0, 0.0][n]).abs() < 1e-3), "{room:?}");
        assert!([0, 1, 2].iter().all(|&n| (room.to_roof[n] - [0.0, 0.0, 0.6][n]).abs() < 1e-3), "{room:?}");
        // No box, one of nothing, and a car that is nowhere.
        assert_eq!(body([0.0; 4], [0.0; 4], placed), None);
        assert_eq!(body([-1.0, f32::NAN, -0.5, 0.0], [1.0, 2.4, 0.7, 0.0], placed), None);
        assert_eq!(body([-1.0, -2.2, -0.5, 0.0], [1.0, 2.4, 0.7, 0.0], |_| [0.0; 3]), None);
    }

    #[test]
    fn up_is_square_to_the_road() {
        // Uphill along y, three up for four ahead; then the same car upside down.
        let at = |r: f32, a: f32| Some(([r, 0.8 * a, 0.6 * a], [0.35, 0.25], [0.0; 3]));
        assert!(close(up(&[at(-0.8, 1.4), at(0.8, 1.4), at(-0.8, -1.4), at(0.8, -1.4)]), [0.0, -0.6, 0.8]));
        assert!(close(up(&[at(0.8, 1.4), at(-0.8, 1.4), at(0.8, -1.4), at(-0.8, -1.4)]), [0.0, -0.6, 0.8]));
        // One is lost, or all are in one place.
        assert_eq!(up(&[None, at(0.8, 1.4), at(-0.8, -1.4), at(0.8, -1.4)]), [0.0, 0.0, 1.0]);
        assert_eq!(up(&[at(0.0, 0.0); 4]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn the_axes_are_those_of_the_engine_s_angles() {
        // (Checked against the engine's own function: turned by 30 degrees about one axis it says 0.5236 for that one alone.)
        let (s, c) = (0.5f32, 0.75f32.sqrt());
        let by = std::f32::consts::FRAC_PI_6;
        assert!(close(axes([by, 0.0, 0.0])[1], [0.0, c, s]) && close(axes([by, 0.0, 0.0])[2], [0.0, -s, c]));
        assert!(close(axes([0.0, by, 0.0])[0], [c, 0.0, -s]) && close(axes([0.0, by, 0.0])[2], [s, 0.0, c]));
        assert!(close(axes([0.0, 0.0, by])[0], [c, s, 0.0]) && close(axes([0.0, 0.0, by])[1], [-s, c, 0.0]));
        let [x, y, z] = axes([0.4, -1.1, 2.3]);
        let cross = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        assert!(close(cross, z), "{cross:?}, {z:?}");
    }
}
