use super::*;

const LEVEL: Axes = Axes { right: [1.0, 0.0, 0.0], forward: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] };
const SOMEWHERE: Vector = [-992.25, 1536.125, 6.5];

fn same(a: Vector, b: Vector) -> bool {
    let far = mix(a, 1.0, b, -1.0);
    dot(far, far) < 1e-8
}

/// Only this, for a tenth of a second.
fn does(free: &mut Free, hand: Hand, fast: f64) -> Axes {
    free.moves(&LEVEL, &hand, 0.1, fast)
}

#[test]
fn a_place_comes_back_from_the_engine_s_tiles() {
    for at in [SOMEWHERE, [0.0; 3], [31.99, -31.99, -80.0], [-32.0, 32.0, 1500.0], [9000.5, -7000.25, 400.0]] {
        assert!(same(unpacked(packed(at).unwrap()), at), "{at:?}");
    }
    // As the engine has it: x and y within their tile, the tiles in one number.
    assert_eq!(packed([-33.0, 65.0, 2.0]), Some([(-1f32).to_bits(), 1f32.to_bits(), 2f32.to_bits(), 0x0002_FFFF]));
    for none in [[f64::NAN, 0.0, 0.0], [0.0, 2e6, 0.0], [-2e6, 0.0, 0.0], [0.0, 0.0, f64::INFINITY]] {
        assert_eq!(packed(none), None, "{none:?}");
    }
}

#[test]
fn a_stick_at_rest_does_nothing_and_is_fine_near_it() {
    let little = eased(0.25, STICK);
    assert!(little > 0.0 && little < 0.08);
    assert_eq!([eased(0.08, STICK), eased(-0.08, STICK).abs(), eased(1.0, STICK), eased(-0.25, STICK), eased(f32::NAN, STICK)], [0.0, 0.0, 1.0, -little, 0.0]);
}

#[test]
fn it_looks_around_from_where_it_is() {
    let mut free = Free::from(SOMEWHERE, &LEVEL);
    let mut axes = LEVEL;
    for _ in 0..18 {
        axes = does(&mut free, Hand { turns: 0.5, raises: 1.0, ..Hand::default() }, 1.0);
    }
    // Over the top, too: nothing stops it there.
    assert!(same(free.at, SOMEWHERE) && axes.are_axes());
    assert!(axes.forward[2] > 0.5 && axes.forward[1] < 0.0);
    // To the right is to the right.
    let mut free = Free::from(SOMEWHERE, &LEVEL);
    assert!(does(&mut free, Hand { turns: 1.0, ..Hand::default() }, 1.0).forward[0] > 0.1);
}

#[test]
fn it_goes_where_it_looks_and_up_in_the_world() {
    let mut free = Free::from(SOMEWHERE, &LEVEL);
    let axes = does(&mut free, Hand { turns: 0.7, raises: 0.9, ..Hand::default() }, 1.0);
    let go = |free: &mut Free, goes, fast| does(free, Hand { goes, ..Hand::default() }, fast);
    go(&mut free, [0.0, 1.0, 0.0], 1.0);
    go(&mut free, [1.0, 0.0, 0.0], 0.5);
    go(&mut free, [0.0, 0.0, -1.0], 1.0);
    let there = mix(mix(SOMEWHERE, 1.0, axes.forward, 0.6), 1.0, axes.right, 0.2);
    assert!(same(free.at, [there[0], there[1], there[2] - 0.26]));
    // The menu's speed at nothing, and both sticks at once.
    let was = free.at;
    go(&mut free, [1.0, 1.0, 1.0], 0.0);
    assert!(same(free.at, was));
    go(&mut free, [0.0, 1.0, 1.0], 1.0);
    let far = mix(free.at, 1.0, was, -1.0);
    assert!(dot(far, far).sqrt() < 0.6);
}

#[test]
fn it_zooms_and_leans_where_it_stands() {
    let mut free = Free::from(SOMEWHERE, &LEVEL);
    assert_eq!(free.wide(45.0), 45.0);
    does(&mut free, Hand { nears: 1.0, ..Hand::default() }, 1.0);
    assert!(free.wide(45.0) < 45.0 && same(free.at, SOMEWHERE));
    (0..200).for_each(|_| _ = does(&mut free, Hand { nears: 1.0, ..Hand::default() }, 1.0));
    assert_eq!(free.wide(45.0), 2.25);
    (0..200).for_each(|_| _ = does(&mut free, Hand { nears: -1.0, ..Hand::default() }, 1.0));
    assert_eq!((free.wide(45.0), free.wide(f32::NAN).is_nan(), free.wide(0.0)), (110.0, true, 0.0));
    // To its left: what was right goes up. Where it looks stays.
    let axes = does(&mut free, Hand { leans: 1.0, ..Hand::default() }, 1.0);
    assert!(axes.are_axes() && same(axes.forward, LEVEL.forward) && axes.right[2] > 0.0 && same(free.at, SOMEWHERE));
}

#[test]
fn what_the_game_s_camera_leans_it_leans_too() {
    for (turned, raised, leans) in [(0.0, 0.0, 0.3), (2.0, 0.6, -0.8), (-3.0, -1.2, 1.4)] {
        let level = Axes::level(turned, raised);
        let (s, c) = f64::sin_cos(leans);
        let game = Axes { right: mix(level.right, c, level.up, s), forward: level.forward, up: mix(level.up, c, level.right, -s) };
        assert!((game.leans() - leans).abs() < 1e-9);
        let ours = Free::from(SOMEWHERE, &game).moves(&game, &Hand::default(), 0.1, 1.0);
        assert!(same(ours.right, game.right) && same(ours.forward, game.forward) && same(ours.up, game.up), "it begins as the game's");
    }
}

#[test]
fn the_sticks_and_triggers_do_what_they_say() {
    let of = |which: u32, cross: u32| hand(|asked| if asked == which { 1.0 } else { 0.0 }, cross);
    assert_eq!(of(0, 0), (Hand::default(), false));
    assert_eq!(of(TO_THE_SIDE, 0).0.goes, [1.0, 0.0, 0.0]);
    assert_eq!(of(BACK, 0).0.goes, [0.0, -1.0, 0.0]);
    assert_eq!((of(RIGHT_TRIGGER, 0).0.goes, of(LEFT_TRIGGER, 0).0.goes), ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]));
    assert_eq!((of(LOOKS_ASIDE, 0).0.turns, of(LOOKS_DOWN, 0).0.raises), (1.0, -1.0));
    let cross = |held| (of(0, held).0.nears, of(0, held).0.leans);
    assert_eq!([UP, DOWN, LEFT, RIGHT, UP | DOWN].map(cross), [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.0, 0.0)]);
    assert!(of(BEGINS_ANEW, 0).1);
}

#[test]
fn the_cross_is_ours_while_the_interface_is_hidden() {
    let now = Instant::now();
    let mut pad = Pad::NEW;
    let mut sees = |held| pad.sees(held, false, now);
    const A: u32 = 4;
    assert_eq!(sees(UP | A), (UP | A, 0));
    // Y down, held, and let go: hidden from then on.
    assert_eq!([sees(Y), sees(Y | UP), sees(UP | A), sees(LEFT)], [(Y, 0), (Y | UP, 0), (A, UP), (0, LEFT)]);
    // And back.
    assert_eq!([sees(Y | UP), sees(UP)], [(Y | UP, 0), (UP, 0)]);
}

#[test]
fn a_y_that_was_not_for_the_interface_hides_nothing() {
    let now = Instant::now();
    // Held already when the camera became ours.
    let mut pad = Pad::NEW;
    assert_eq!([pad.sees(Y, false, now), pad.sees(UP, false, now)], [(Y, 0), (UP, 0)]);
    // Let go while a light is moved.
    let mut pad = Pad::NEW;
    pad.sees(0, false, now);
    pad.sees(Y, false, now);
    assert_eq!([pad.sees(Y, true, now), pad.sees(0, true, now), pad.sees(UP, false, now)], [(Y, 0), (0, 0), (UP, 0)]);
    // The cross is the game's while one is, hidden or not.
    let mut pad = Pad { down: false, counts: false, hidden: Some(now) };
    assert_eq!([pad.sees(UP, true, now), pad.sees(UP, false, now)], [(UP, 0), (0, UP)]);
}

#[test]
fn a_menu_that_asks_is_there() {
    let now = Instant::now();
    let mut pad = Pad { down: false, counts: false, hidden: Some(now) };
    pad.the_menu_is_there(now + Duration::from_millis(500));
    assert_eq!(pad.sees(UP, false, now), (0, UP), "it had something to finish");
    pad.the_menu_is_there(now + Duration::from_millis(1500));
    assert_eq!(pad.sees(UP, false, now), (UP, 0));
}

/// The object that leads the camera and the camera, as much as is read and written of them.
struct Engine {
    object: Vec<u32>,
    camera: Vec<u32>,
}

impl Engine {
    fn new() -> Engine {
        let mut engine = Engine { object: vec![0; 0x440 / 4], camera: vec![0; 0xD0 / 4] };
        engine.object[SPEED / 4] = 1f32.to_bits();
        engine.updates();
        engine
    }

    /// What the engine's own update writes.
    fn updates(&mut self) {
        for (at, axis) in [(RIGHT_AXIS, LEVEL.right), (FORWARD_AXIS, LEVEL.forward), (UP_AXIS, LEVEL.up)] {
            (0..3).for_each(|i| self.camera[at / 4 + i] = (axis[i] as f32).to_bits());
        }
        self.camera[AT / 4..AT / 4 + 4].copy_from_slice(&packed(SOMEWHERE).unwrap());
        self.camera[SEES / 4] = 45f32.to_bits();
    }

    fn at(&self) -> Vector {
        unpacked(self.camera[AT / 4..AT / 4 + 4].try_into().unwrap())
    }

    fn frame(&mut self, ours: &mut Ours, anew: bool, hand: Hand, now: Instant) {
        self.updates();
        // SAFETY: this test's own.
        unsafe { ours.follows(self.object.as_ptr() as usize, self.camera.as_mut_ptr() as usize, anew, &hand, now) }
    }
}

#[test]
fn the_engine_s_camera_becomes_ours_with_the_first_move_and_the_engine_s_when_it_begins_anew() {
    let (mut engine, mut ours) = (Engine::new(), Ours::default());
    let mut now = Instant::now();
    let mut frame = |engine: &mut Engine, ours: &mut Ours, anew, hand| {
        now += Duration::from_millis(10);
        engine.frame(ours, anew, hand, now);
    };
    let forward = Hand { goes: [0.0, 1.0, 0.0], ..Hand::default() };
    let before = engine.camera.clone();
    frame(&mut engine, &mut ours, false, Hand::default());
    assert!(engine.camera == before && ours.free.is_none(), "nobody has moved it");
    for _ in 0..100 {
        frame(&mut engine, &mut ours, false, forward);
    }
    let there = [SOMEWHERE[0], SOMEWHERE[1] + 6.0, SOMEWHERE[2]];
    assert!(dot(mix(engine.at(), 1.0, there, -1.0), [0.0, 1.0, 0.0]).abs() < 0.02, "a second of it: {:?}", engine.at());
    // It stays there without a hand, through every update of the engine's.
    let was = engine.at();
    (0..5).for_each(|_| frame(&mut engine, &mut ours, false, Hand::default()));
    assert!(same(engine.at(), was));
    frame(&mut engine, &mut ours, true, forward);
    assert!(same(engine.at(), SOMEWHERE) && ours.free.is_none());
    frame(&mut engine, &mut ours, false, Hand::default());
    assert!(same(engine.at(), SOMEWHERE));
}

#[test]
fn another_camera_begins_from_its_own_place_and_what_is_none_stays() {
    let (mut engine, mut ours) = (Engine::new(), Ours::default());
    let now = Instant::now();
    let zoom = Hand { nears: 1.0, ..Hand::default() };
    engine.frame(&mut ours, false, zoom, now);
    engine.frame(&mut ours, false, zoom, now + Duration::from_millis(100));
    assert!(ours.free.unwrap().near > 0.0);
    assert!(f32::from_bits(engine.camera[SEES / 4]) < 45.0);
    let mut other = Engine::new();
    other.frame(&mut ours, false, Hand::default(), now + Duration::from_millis(200));
    assert!(ours.free.is_none() && f32::from_bits(other.camera[SEES / 4]) == 45.0);
    // Axes that are none.
    let mut none = Engine::new();
    none.camera[RIGHT_AXIS / 4] = 0;
    let before = none.camera.clone();
    // SAFETY: this test's own.
    unsafe { ours.follows(none.object.as_ptr() as usize, none.camera.as_mut_ptr() as usize, false, &zoom, now + Duration::from_millis(300)) };
    assert!(none.camera == before && ours.free.is_none());
}

#[test]
fn a_long_pause_does_not_throw_it_away() {
    let (mut engine, mut ours) = (Engine::new(), Ours::default());
    let now = Instant::now();
    let forward = Hand { goes: [0.0, 1.0, 0.0], ..Hand::default() };
    engine.frame(&mut ours, false, forward, now);
    engine.frame(&mut ours, false, forward, now + Duration::from_secs(60));
    assert!(engine.at()[1] - SOMEWHERE[1] < 0.61);
}

/// (One test: the program's own state.)
#[test]
fn the_title_sees_every_button_but_while_the_camera_is_free_and_the_interface_hidden() {
    UNTIL.store(0, Relaxed);
    assert_eq!([Y, 0, UP].map(buttons), [Y, 0, UP]);
    let far = clock() + 60_000;
    UNTIL.store(far, Relaxed);
    assert_eq!([0, Y, 0, UP | 4].map(buttons), [0, Y, 0, 4]);
    assert_eq!(OF_THE_CROSS.load(Relaxed), UP);
    // The camera is gone, or no longer free: at once, and for good.
    while clock() < 2 {
        std::thread::yield_now();
    }
    UNTIL.store(1, Relaxed);
    assert_eq!([UP, UP].map(buttons), [UP, UP]);
    assert_eq!((OF_THE_CROSS.load(Relaxed), UNTIL.load(Relaxed)), (0, 0));
    UNTIL.store(far, Relaxed);
    assert_eq!([0, UP].map(buttons), [0, UP], "it begins with the interface");
    UNTIL.store(0, Relaxed);
}
