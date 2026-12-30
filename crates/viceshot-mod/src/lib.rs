//! ViceShot as one file in Vodka's `mods` folder, for the program its authors give out, whose files stay as they are.
//!
//! Vodka loads mods before it makes the card's device, and asks NVIDIA's library for its functions by name after that ([`door`]). This is asked first,
//! hands on NVIDIA's own functions, and stays before two of them: once DLSS has written its picture, ViceShot draws on it ([`pass`]), on the same list.
//! No place in Vodka's program is known here, and NVIDIA's files and functions are as they were.
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

mod door;
mod game;
mod measure;
mod pads;
mod pass;

/// This file, as Windows has loaded it.
static ITSELF: OnceLock<usize> = OnceLock::new();

/// Where this file lies.
pub(crate) fn folder() -> Option<PathBuf> {
    PathBuf::from(name_of(HMODULE(*ITSELF.get()? as *mut c_void))).parent().map(PathBuf::from)
}

/// A line in `ViceShot.log`, beside this file; it begins anew each time.
pub(crate) fn say(line: impl std::fmt::Display) {
    static FILE: Mutex<Option<Option<std::fs::File>>> = Mutex::new(None);
    let mut file = FILE.lock().unwrap_or_else(PoisonError::into_inner);
    let file = file.get_or_insert_with(|| {
        let path = std::env::var_os("VICESHOT_JOURNAL").map(PathBuf::from).or_else(|| Some(folder()?.join("ViceShot.log")))?;
        std::fs::File::create(path).ok()
    });
    if let Some(to) = file {
        let _ = writeln!(to, "{line}");
    }
}

pub(crate) fn name_of(module: HMODULE) -> String {
    let mut name = [0u16; 1024];
    // SAFETY: a buffer of ours; for no module at all it is the program's own name.
    let long = unsafe { GetModuleFileNameW((!module.is_invalid()).then_some(module), &mut name) } as usize;
    String::from_utf16_lossy(&name[..long])
}

struct Lines;
impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        say(String::from_utf8_lossy(bytes).trim_end());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HMODULE, reason: u32, _: *mut c_void) -> i32 {
    if reason == windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH {
        let _ = ITSELF.set(module.0 as usize);
        let program = name_of(HMODULE::default());
        say(format_args!("ViceShot {} in {}", env!("CARGO_PKG_VERSION"), program.rsplit('\\').next().unwrap_or_default()));
        // SAFETY: the program's own table of what it asks other files for; nothing else of it runs while this file is being loaded.
        match unsafe { door::open() } {
            Ok(()) => say("door: the program's GetProcAddress goes through ViceShot"),
            Err(why) => say(format_args!("door: {why}; everything stays as it is")),
        }
        // What ViceShot has to say goes to the same file.
        let _ = tracing_subscriber::fmt().with_ansi(false).without_time().with_writer(|| Lines).try_init();
        if let Err(why) = game::wait() {
            say(format_args!("game: {why}; its menu stays its own"));
        }
    }
    1
}
