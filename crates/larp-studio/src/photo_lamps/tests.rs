use super::*;
use std::cell::RefCell;

thread_local! {
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn seen(what: String) {
    SEEN.with_borrow_mut(|all| all.push(what));
}

extern "system" fn creates(plan: usize, must: u32) -> usize {
    seen(format!("creates {must}"));
    // SAFETY: the test's plan; its first word says whether there is a model.
    if unsafe { (plan as *const u64).read() } == 0 { 0 } else { 0x7411 }
}

extern "system" fn counts(budget: usize, one: &Counted) {
    seen(format!("counts at {budget:#x}: {} of kind {}", one.more, one.kind));
}

extern "system" fn finishes(thing: usize, _plan: usize) {
    seen(format!("finishes {thing:#x}"));
}

/// Places of which so many are taken, as the engine keeps them.
fn places(all: u32, taken: u32) -> [u32; 5] {
    [0, 0, 0x20, all, taken]
}

/// A plan as the engine's function for lamps fills it in.
fn plan(there: bool) -> [u64; 0x14] {
    let mut plan = [0u64; 0x14];
    plan[0] = u64::from(there);
    let bytes = plan.as_mut_ptr() as usize;
    // SAFETY: inside of it.
    unsafe {
        ((bytes + HOW) as *mut u8).write(2);
        ((bytes + MODEL) as *mut u32).write(NONE);
        ((bytes + KIND) as *mut u16).write(13);
    }
    plan
}

fn asked(kind: &[u32; 5], things: &[u32; 5], there: bool) -> (usize, Vec<String>) {
    let kept = [kind.as_ptr() as usize, things.as_ptr() as usize];
    let budget = 0x1_0000usize;
    let engine = Engine { creates, counts, finishes, places: [&raw const kept[0] as usize, &raw const kept[1] as usize], budget: &raw const budget as usize };
    let plan = plan(there);
    SEEN.with_borrow_mut(Vec::clear);
    // SAFETY: all of it is this test's own.
    let made = unsafe { all_the_same(&engine, plan.as_ptr() as usize) };
    (made, SEEN.with_borrow(Clone::clone))
}

#[test]
fn what_was_refused_is_made_counted_and_finished_in_the_engine_s_order() {
    // As it was in the game.
    let (made, seen) = asked(&places(5750, 5175), &places(27500, 11617), true);
    assert_eq!(made, 0x7411);
    assert_eq!(seen, ["creates 1", "counts at 0x11540: 1 of kind 13", "finishes 0x7411"]);
}

#[test]
fn without_room_or_a_model_nothing_is_made_or_counted() {
    assert_eq!(asked(&places(5750, 5750 - STAY), &places(27500, 100), true), (0, vec![]));
    assert_eq!(asked(&places(5750, 5175), &places(27500, 27500), true), (0, vec![]));
    assert_eq!(asked(&places(5750, 5175), &places(27500, 100), false), (0, vec!["creates 1".to_string()]));
    // SAFETY: a place of this test's own with nothing in it.
    assert_eq!(unsafe { free(&raw const *Box::new(0usize) as usize) }, 0);
}

#[test]
fn it_is_counted_as_the_engine_counts_it() {
    assert_eq!((size_of::<Counted>(), std::mem::offset_of!(Counted, more), std::mem::offset_of!(Counted, usual)), (0x18, 8, 0xC));
    assert_eq!((std::mem::offset_of!(Counted, has_model), std::mem::offset_of!(Counted, not_placed), std::mem::offset_of!(Counted, none)), (0x10, 0x11, 0x14));
    let mut plan = plan(true);
    let at = plan.as_mut_ptr() as usize;
    // SAFETY: the test's plan.
    let one = unsafe { counted(at) };
    assert_eq!((one.kind, one.zero, one.more, one.usual, one.has_model, one.not_placed, one.none), (13, 0, 1, 0x100, 0, 0, NONE));
    // SAFETY: as above.
    let other = unsafe {
        ((at + HOW) as *mut u8).write(1);
        ((at + MODEL) as *mut u32).write(0xB00_0083);
        counted(at)
    };
    assert_eq!((other.has_model, other.not_placed), (1, 1));
}
