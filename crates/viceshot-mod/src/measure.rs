//! Only where a folder `ViceShot_mesure` lies beside this file: for every photo that is taken, the picture as DLSS had left it, an eighth as wide and high,
//! is kept there under the photo's name. Both together say what the game makes of DLSS's light, which ViceShot's colours were made for.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::pass::{Kit, Ours, barrier, err, room, texture};
use crate::say;

const EVERY: Duration = Duration::from_millis(250);
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const COPY: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;

fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(|| Some(crate::folder()?.join("ViceShot_mesure")).filter(|folder| folder.is_dir())).as_deref()
}

/// Whether this frame is to be kept: while the studio is open, four times a second.
pub(crate) fn due() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if folder().is_none() || !larp_studio::is_open() {
        return false;
    }
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let due = last.is_none_or(|last| last.elapsed() >= EVERY);
    if due {
        *last = Some(Instant::now());
    }
    due
}

pub(crate) struct Measure {
    /// How large DLSS's picture is, and ours of it.
    pub(crate) of: [u32; 2],
    size: [u32; 2],
    pitch: u32,
    small: ID3D12Resource,
    back: ID3D12Resource,
    at: *const u8,
    /// The frame whose picture is on its way.
    comes: Option<u32>,
    last: Option<Vec<u8>>,
    newest: Option<SystemTime>,
}

impl Measure {
    pub(crate) fn new(device: &ID3D12Device, of: [u32; 2]) -> Result<Measure, String> {
        let size = of.map(|n| (n / 8).max(1));
        let pitch = (size[0] * 8).next_multiple_of(256);
        let back = room(device, D3D12_HEAP_TYPE_READBACK, u64::from(pitch * size[1]) + 1024)?;
        let mut at = std::ptr::null_mut();
        // SAFETY: a buffer of ours that is read by the processor.
        unsafe { back.Map(0, None, Some(&mut at)) }.map_err(err("a measure"))?;
        let small = texture(device, size, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, READ)?;
        Ok(Measure { of, size, pitch, small, back, at: at.cast(), comes: None, last: None, newest: newest().map(|(_, when)| when) })
    }

    pub(crate) fn keeps(&self) -> [ID3D12Resource; 2] {
        [self.small.clone(), self.back.clone()]
    }

    /// Takes in the last one if the card is through with it, and asks for this one.
    ///
    /// # Safety
    /// As for [`Ours::run`]; `output` is DLSS's picture, and `bright` can be read by a program.
    #[expect(clippy::too_many_arguments)]
    pub(crate) unsafe fn turn(
        &mut self, ours: &Ours, list: &ID3D12GraphicsCommandList, kit: &Kit, output: &ID3D12Resource, bright: &ID3D12Resource, through: u32, number: u32,
    ) {
        if self.comes.is_some_and(|comes| comes > through) {
            return;
        }
        let long = (self.pitch * self.size[1]) as usize;
        let after = long.next_multiple_of(512);
        if self.comes.take().is_some() {
            // SAFETY: mapped, as long as this, and the card is through with it.
            let all = unsafe { std::slice::from_raw_parts(self.at, after + 8) };
            let mut file: Vec<u8> = [self.size[0], self.size[1], self.pitch].iter().flat_map(|n| n.to_le_bytes()).collect();
            file.extend_from_slice(&all[after..]);
            file.extend_from_slice(&all[..long]);
            self.last = Some(file);
        }
        self.keep();
        // SAFETY: the caller's.
        unsafe {
            list.ResourceBarrier(&[barrier(&self.small, READ, WRITE)]);
            ours.run(list, kit, 5, &ours.smaller, self.size, [0; 2], &[], &[output, &self.small]);
            list.ResourceBarrier(&[barrier(&self.small, WRITE, COPY), barrier(bright, READ, COPY)]);
            let parts = [(&self.small, DXGI_FORMAT_R16G16B16A16_FLOAT, self.size, self.pitch, 0), (bright, DXGI_FORMAT_R32_FLOAT, [2, 1], 256, after as u64)];
            for (from, format, [width, height], pitch, offset) in parts {
                let place = |of: &ID3D12Resource, kind, how| D3D12_TEXTURE_COPY_LOCATION {
                    // (A borrowed pointer the call never releases.)
                    pResource: std::mem::transmute_copy(of),
                    Type: kind,
                    Anonymous: how,
                };
                let footprint = D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: width, Height: height, Depth: 1, RowPitch: pitch };
                let to = D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: offset, Footprint: footprint } };
                let to = place(&self.back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, to);
                let from = place(from, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            }
            list.ResourceBarrier(&[barrier(&self.small, COPY, READ), barrier(bright, COPY, READ)]);
        }
        self.comes = Some(number);
    }

    /// With a new photo there, the last picture is that photo's.
    fn keep(&mut self) {
        let (Some(folder), Some(last), Some((photo, when))) = (folder(), &self.last, newest()) else { return };
        if self.newest.is_some_and(|before| when <= before) {
            return;
        }
        self.newest = Some(when);
        let Some(name) = photo.file_stem() else { return };
        let kept = std::fs::write(folder.join(name).with_extension("viceshot"), last).is_ok();
        say(format_args!("measure: {}", if kept { "kept for the last photo" } else { "it cannot be written" }));
    }
}

/// The photo that was taken last.
fn newest() -> Option<(PathBuf, SystemTime)> {
    static PHOTOS: OnceLock<Option<PathBuf>> = OnceLock::new();
    let photos = PHOTOS.get_or_init(|| larp_core::config::Config::load().and_then(|c| c.data_subdir("screenshots")).ok()).as_ref()?;
    std::fs::read_dir(photos)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .max_by_key(|&(_, when)| when)
}
