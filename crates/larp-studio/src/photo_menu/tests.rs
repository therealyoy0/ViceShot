use std::sync::Mutex;

use super::*;

/// (The settings are the whole program's.)
static ONE: Mutex<()> = Mutex::new(());

fn ask(given: &[i32], wants: u32) -> u64 {
    let given: Vec<u64> = given.iter().map(|&v| v as u32 as u64).collect();
    let mut back = u64::MAX;
    command(&mut Call { given: given.as_ptr(), back: &mut back, gives: given.len() as u32, wants });
    back
}

#[test]
fn the_script_sets_and_asks_what_is_ours_and_the_rest_is_the_engine_s() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    static CALLED: AtomicU32 = AtomicU32::new(0);
    extern "system" fn engine(_: *mut Call) {
        CALLED.fetch_add(1, Relaxed);
    }
    ENGINES_COMMAND.store(engine as *const () as usize, Release);
    begin_anew();
    for (i, begins) in BEGINS.into_iter().enumerate() {
        assert_eq!(ask(&[FIRST + i as i32], 1), begins as u64);
        // Never more than there is, nor less than nothing.
        ask(&[FIRST + i as i32, 5000], 0);
        assert_eq!(ask(&[FIRST + i as i32], 1), MOST[i] as u64);
        ask(&[FIRST + i as i32, -3], 0);
        assert_eq!(ask(&[FIRST + i as i32], 1), 0);
    }
    // Numbers of the game's, and none at all.
    for other in [i32::MIN, -1, 0, 40, FIRST - 1, FIRST + SETTINGS as i32, i32::MAX] {
        ask(&[other, 7], 0);
        assert_eq!(ask(&[other], 1), 0);
        assert_eq!(ask(&[other, 0, 1], 1), 0);
    }
    assert_eq!(CALLED.load(Relaxed), 0);
    ask(&[], 0);
    assert_eq!(CALLED.load(Relaxed), 1, "the game's own call");
    begin_anew();
}

#[test]
fn every_one_of_several_has_its_name() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let named: Vec<usize> = SEVERAL.iter().map(|several| several.0).collect();
    assert_eq!(named, [0, 6, 9, 10, 13, 14, 16, 17, FILE, FREE]);
    assert_eq!(SEVERAL[8].2 as usize, Kind::ALL.len());
    assert_eq!(SEVERAL[7].2 as usize, BARS.len());
    for (setting, first, many) in SEVERAL {
        let setting = setting as i32;
        for n in 0..many {
            let text = ask(&[FIRST + setting, n as i32, 1], 1) as u32;
            assert_eq!(text, FIRST_TEXT + first + n);
            assert!(!TEXTS[(text - FIRST_TEXT) as usize].is_empty());
        }
        assert_eq!(ask(&[FIRST + setting, many as i32, 1], 1), 0);
        assert_eq!(ask(&[FIRST + setting, -1, 1], 1), 0);
        assert_eq!(MOST[setting as usize], many as i32 - 1);
    }
}

#[test]
fn as_it_begins_the_picture_stays_as_it_is() {
    let begins = Look::of(BEGINS);
    assert!(!begins.does() && !begins.looks_around());
    let with = |i: usize, value: i32| {
        let mut values = BEGINS;
        values[i] = value;
        Look::of(values)
    };
    let all = [
        (0, false), (2, true), (3, false), (4, false), (5, true), (6, true), (9, false), (10, false), (12, true), (14, false), (17, false), (18, false),
        (19, false), (RUSH, false), (LIGHT, false),
    ];
    for (i, around) in all {
        let look = with(i, 1);
        assert!(look.does(), "setting {i}");
        assert_eq!(look.looks_around(), around, "setting {i}");
        assert_eq!(look.asks_for_the_car(), [SPIN, RUSH, LIGHT].contains(&i), "setting {i}");
    }
    // How much, and where, of nothing.
    for i in [1, 7, 8, 11, 13, 15, 16, FREE] {
        assert!(!with(i, 10).does());
    }
    let none = |i: usize, strength: usize| {
        let mut values = BEGINS;
        (values[i], values[strength]) = (1, 0);
        Look::of(values).does()
    };
    assert!(!none(0, 1) && !none(6, 7) && !none(10, 11) && !none(14, 15));
    assert_eq!((with(17, 3).bars, with(19, 100).spin, with(19, 50).spin), (2.39, TURN, 0.5 * TURN));
    assert_eq!((with(RUSH, 100).rush, with(RUSH, 0).rush), (TAKEN, 0.0));
    assert_eq!([0, 25, 50, 75, 100].map(|value| with(LIGHT, value).light), [-2.0, -1.0, 0.0, 1.0, 2.0]);
}

#[test]
fn it_is_forgotten_a_while_after_the_studio_was_closed() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    begin_anew();
    set(FIRST, 3);
    turn(true);
    (1..CLOSED).for_each(|_| turn(false));
    assert_eq!(value(FIRST), 3);
    turn(true);
    (1..CLOSED).for_each(|_| turn(false));
    assert_eq!(value(FIRST), 3, "it was open in between");
    turn(false);
    assert_eq!(value(FIRST), 0);
}

#[test]
fn the_recipe_stays_inside_of_what_it_changes_and_writes_nothing_twice() {
    let mut written: Vec<(u32, u32)> = PIECES
        .iter()
        .map(|piece| match *piece {
            Piece::Theirs(to, from, long) => {
                assert!(ORIGINAL.iter().any(|&(at, all, _)| at <= from && from + long <= at + all), "{from:#x} is compared first");
                (to, to + long)
            }
            Piece::Ours(to, bytes) => (to, to + bytes.len() as u32),
        })
        .collect();
    written.sort_unstable();
    assert!(written.windows(2).all(|two| two[0].1 <= two[1].0));
    assert!(written.iter().all(|&(from, to)| ORIGINAL.iter().any(|&(at, all, _)| at <= from && to <= at + all)));
    assert!(ORIGINAL.iter().all(|&(at, long, _)| (at + long) as usize <= SCRIPT_BYTES));
    assert_eq!(ORIGINAL.len(), RESULT.len());
    assert!(put_together(&vec![0; SCRIPT_BYTES]).is_err(), "another script stays as it is");
}

/// With the game's own script, for whoever has it: `LARP_TEST_GAMEMODES` names a file with its code alone.
#[test]
fn the_game_s_script_becomes_what_was_checked() {
    let Some(code) = std::env::var_os("LARP_TEST_GAMEMODES").map(|path| std::fs::read(path).unwrap()) else { return };
    assert_eq!(code.len(), SCRIPT_BYTES);
    // As the engine makes it: the script, and its code.
    let mut script = vec![0u64; 0x200 / 8];
    script[ITS_NUMBER / 8] = u64::from(NUMBER);
    script[CODE / 8] = code.as_ptr() as u64;
    script[LONG / 8] = SCRIPT_BYTES as u64;
    extern "system" fn engine(place: usize, places: usize) -> usize {
        assert_eq!(places, 7);
        place
    }
    ENGINES_MAKES_ONE.store(engine as *const () as usize, Release);
    let place = script.as_ptr() as usize;
    let same = |hashes: &dyn Fn(usize) -> u64| ORIGINAL.iter().enumerate().all(|(i, part)| hash(within(&code, part)) == hashes(i));
    assert!(same(&|i| ORIGINAL[i].2));
    // Another script goes by.
    script[ITS_NUMBER / 8] = 5;
    assert_eq!(makes_one(place, 7), place);
    assert!(same(&|i| ORIGINAL[i].2) && !OURS_NOW.load(Relaxed));
    // (Above its number the engine has something else.)
    script[ITS_NUMBER / 8] = 4 << 32 | u64::from(NUMBER);
    assert_eq!(makes_one(place, 7), place);
    assert!(same(&|i| RESULT[i]) && OURS_NOW.load(Relaxed));
    // Made anew from memory, it is ours already.
    makes_one(place, 7);
    assert!(same(&|i| RESULT[i]) && OURS_NOW.load(Relaxed));
    // One that is not as the recipe knows it stays as it is.
    let mut other = code.clone();
    other[ORIGINAL[0].0 as usize] ^= 1;
    let before = other.clone();
    script[CODE / 8] = other.as_ptr() as u64;
    makes_one(place, 7);
    assert!(other == before && !OURS_NOW.load(Relaxed));
}

#[test]
fn our_texts_come_from_us_and_all_others_from_the_engine() {
    extern "system" fn engine(many: u32, set: usize, number: u32) -> usize {
        many as usize + set + number as usize
    }
    ENGINES_FINDS.store(engine as *const () as usize, Release);
    let _ = OURS.set(TEXTS.iter().map(|words| Text { functions: 7, words: words.as_ptr() }).collect());
    assert_eq!(finds(1, 2, 3), 6);
    assert_eq!(finds(1, 0, FIRST_TEXT - 1), FIRST_TEXT as usize);
    let after = FIRST_TEXT + TEXTS.len() as u32;
    assert_eq!(finds(1, 0, after), after as usize + 1);
    for (i, words) in TEXTS.iter().enumerate() {
        let text = finds(1, 2, FIRST_TEXT + i as u32) as *const Text;
        // SAFETY: one of ours.
        assert_eq!(unsafe { ((*text).functions, (*text).words) }, (7, words.as_ptr()));
    }
}

#[test]
fn the_wheels_are_looked_for_when_the_player_has_them_turn() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let looked = || super::super::wheels::tests::LOOKED.load(Relaxed);
    begin_anew();
    let before = looked();
    // Another setting, and this one at nothing.
    ask(&[FIRST + 2, 50], 0);
    ask(&[FIRST + SPIN as i32, 0], 0);
    assert_eq!(looked(), before);
    // Every step of it, and a tab that opens then.
    ask(&[FIRST + SPIN as i32, 5], 0);
    ask(&[FIRST + SPIN as i32, 10], 0);
    assert_eq!(ask(&[FIRST + SPIN as i32], 1), 10);
    assert_eq!(looked(), before + 3);
    // The world that goes past the car needs them too.
    begin_anew();
    ask(&[FIRST + RUSH as i32, 5], 0);
    assert_eq!(looked(), before + 4);
    // And whoever makes the car brighter or darker needs to know where it is.
    begin_anew();
    ask(&[FIRST + LIGHT as i32, 50], 0);
    assert_eq!(looked(), before + 4);
    ask(&[FIRST + LIGHT as i32, 45], 0);
    assert_eq!(looked(), before + 5);
    begin_anew();
}

#[test]
fn every_language_has_every_text() {
    assert!(TEXTS.iter().all(|text| !text.is_empty() && text.to_bytes().is_ascii()));
    for (name, translated) in TRANSLATED {
        assert_eq!(translated.len(), TEXTS.len(), "{name}");
        for (text, english) in translated.iter().zip(TEXTS) {
            assert!(!text.is_empty() && text.to_str().is_ok(), "{name}: {english:?}");
        }
    }
    // Every number of a text that is one of several is in there.
    assert!(SEVERAL.iter().all(|&(_, first, many)| (first + many) as usize <= TEXTS.len()));
}

#[test]
fn a_game_in_french_has_french_texts_and_all_others_english_ones() {
    let wheels = TEXTS.iter().position(|&text| text == c"Spins the wheels of the last vehicle you drove.").unwrap();
    for name in ["fr-FR", "fr-CA", "fr", "FR_fr"] {
        assert_eq!((texts(name)[0], texts(name)[wheels].to_str().unwrap()), (c"Cadrage", "Fait tourner les roues du dernier véhicule conduit."), "{name}");
    }
    for name in ["en-US", "en-GB", "de-DE", "frr-DE", "fy-NL", ""] {
        assert_eq!(texts(name), TEXTS, "{name}");
    }
}

#[test]
fn what_photos_are_written_as_stays_when_the_studio_is_closed() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    begin_anew();
    for (i, kind) in Kind::ALL.into_iter().enumerate() {
        set(FIRST + FILE as i32, i as i32);
        set(FIRST, 1);
        assert_eq!(kind, super::kind());
        begin_anew();
        assert_eq!((super::kind(), value(FIRST)), (kind, 0));
        // It changes nothing in the picture.
        assert!(!Look::of(std::array::from_fn(|i| VALUES[i].load(Relaxed))).does());
    }
    set(FIRST + FILE as i32, 0);
}

/// Both calls lead to the function whose place [`finds`] hands on to.
#[test]
fn what_is_ours_of_a_text_are_the_two_calls_of_the_engines_function() {
    for (rva, call) in ASK_IT {
        assert_eq!(call[0], 0xE8);
        let far = i32::from_le_bytes(call[1..].try_into().unwrap());
        assert_eq!((rva + 5).wrapping_add_signed(far as isize), FINDS);
    }
}

#[test]
fn the_camera_is_the_game_s_until_the_player_says_so_and_again_when_the_studio_was_closed() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    begin_anew();
    assert!(!free());
    ask(&[FIRST + FREE as i32, 1], 0);
    assert!(free());
    // It is one of two, and nothing of the picture's.
    assert_eq!((ask(&[FIRST + FREE as i32], 1), MOST[FREE]), (1, 1));
    assert!(!Look::of(std::array::from_fn(|i| VALUES[i].load(Relaxed))).does());
    begin_anew();
    assert!(!free());
}
