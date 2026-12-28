//! What a mod has changed before us is still found, and still asked.
use super::*;
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};

/// `lea eax, [rcx + 1]`, and nothing that matters until it returns.
const ENGINES: [u8; 10] = [0x8D, 0x41, 0x01, 0x0F, 0x1F, 0x40, 0x00, 0x90, 0x90, 0xC3];
static OF_THE_MOD: AtomicUsize = AtomicUsize::new(0);
static OF_OURS: AtomicUsize = AtomicUsize::new(0);

extern "system" fn the_mod(n: u32) -> u32 {
    // SAFETY: the engine's, as the mod found it.
    let engine: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(OF_THE_MOD.load(Relaxed)) };
    if n == 7 { 700 } else { engine(n) }
}

extern "system" fn ours(n: u32) -> u32 {
    // SAFETY: what there was before us.
    let before: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(OF_OURS.load(Relaxed)) };
    if n == 9 { 900 } else { before(n) }
}

fn page(code: &[u8]) -> usize {
    // SAFETY: a page of our own, big enough for the few bytes.
    unsafe {
        let page = VirtualAlloc(None, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
        page as usize
    }
}

fn function() -> Function {
    Function { rva: 0, entry: &ENGINES[..7], rip_relative: &[] }
}

#[test]
fn a_mod_that_was_there_first_is_asked_after_us() {
    let base = page(&ENGINES);
    let call = |n| {
        // SAFETY: the function of the page.
        let f: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(base) };
        f(n)
    };
    // SAFETY: nobody runs the page's code meanwhile.
    unsafe {
        before(base, &function(), the_mod as *const () as usize, &OF_THE_MOD, "a test's").unwrap();
        assert_eq!([call(1), call(7), call(9)], [2, 700, 10]);
        assert!(before(base, &function(), ours as *const () as usize, &OF_OURS, "a test's").is_err());
        in_front(base, &function(), ours as *const () as usize, &OF_OURS, "a test's").unwrap();
    }
    assert_eq!([call(1), call(7), call(9)], [2, 700, 900]);
}

#[test]
fn other_code_stays_as_it_is() {
    let other = [0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0xC3];
    let base = page(&other);
    let kept = AtomicUsize::new(0);
    // SAFETY: the page is code, and nobody runs it.
    unsafe {
        assert!(in_front(base, &function(), ours as *const () as usize, &kept, "a test's").is_err());
        assert_eq!(std::slice::from_raw_parts(base as *const u8, other.len()), other);
    }
    assert_eq!(kept.load(Relaxed), 0);
}
