//! The picture the photo studio keeps: what the window shows a few frames after the player asked for it, as a file ([`Kind`]). The player's choice
//! stays from one start to the next.
use std::path::Path;

use larp_gpu::capture::photo::{Shot, capture_shot};
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::coded;

/// So many frames later than it was asked for it is taken: the ones before may still have the studio's menu.
const LATER: u64 = 3;

/// What a photo is written as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// All of it, in ordinary colours.
    #[default]
    Png,
    /// Much smaller, and hardly to be told from it.
    Jpeg,
    /// JPEG XR, with the light of a screen in HDR: what Windows writes itself of such a screen.
    Hdr,
}

impl Kind {
    /// In the order of the studio's menu.
    pub(crate) const ALL: [Kind; 3] = [Kind::Png, Kind::Jpeg, Kind::Hdr];

    pub(crate) fn ending(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Hdr => "jxr",
        }
    }
}

/// What the last photo was written as.
const REMEMBERED: &str = "format.txt";

fn remembered(folder: &Path) -> Kind {
    let ending = std::fs::read_to_string(folder.join(REMEMBERED)).unwrap_or_default();
    Kind::ALL.into_iter().find(|kind| kind.ending() == ending.trim()).unwrap_or_default()
}

pub(crate) fn last_kind() -> Kind {
    let folder = larp_core::config::Config::load().and_then(|c| c.data_subdir("screenshots"));
    folder.map_or(Kind::default(), |folder| remembered(&folder))
}

/// The window's picture as a file for `folder`, once the window has shown it, and what that file's name ends with. Who asks waits for it.
pub fn take(folder: &Path) -> Result<(Vec<u8>, &'static str), String> {
    let wanted = crate::photo_menu::kind();
    if remembered(folder) != wanted {
        // (It is only for the next start.)
        let _ = std::fs::write(folder.join(REMEMBERED), wanted.ending());
    }
    let shot = capture_shot(LATER).map_err(|e| e.to_string())?;
    written(&shot, wanted).map(|(file, kind)| (file, kind.ending()))
}

/// A photo that cannot be what was asked for is a PNG.
fn written(shot: &Shot, kind: Kind) -> Result<(Vec<u8>, Kind), String> {
    let png = || Ok((shot.png().map_err(|e| e.to_string())?, Kind::Png));
    let made = match kind {
        Kind::Png => return png(),
        Kind::Jpeg => jpeg(shot),
        Kind::Hdr => hdr(shot),
    };
    made.map(|made| (made, kind)).or_else(|why| {
        let png = png()?;
        tracing::warn!("photo studio: no {} of this photo, but a png: {why}", kind.ending());
        Ok(png)
    })
}

/// The rows of what the window showed, four bytes a texel.
fn rows(shot: &Shot) -> Result<impl Iterator<Item = &[u8]>, String> {
    let [width, height] = shot.size.map(|n| n as usize);
    if width == 0 || height == 0 || shot.pitch < 4 * width || shot.rows.len() < shot.pitch * (height - 1) + 4 * width {
        return Err("the window's picture is cut short".into());
    }
    Ok(shot.rows.chunks(shot.pitch).take(height).map(move |row| &row[..4 * width]))
}

/// The values of a texel of ten bits a colour.
fn ten(t: &[u8]) -> [u32; 3] {
    let word = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
    [word & 1023, word >> 10 & 1023, word >> 20 & 1023]
}

/// How a texel of the window is seen on an ordinary screen: red, green, blue.
fn seen(shot: &Shot) -> Result<impl Fn(&[u8]) -> [u8; 3], String> {
    let format = match shot.format {
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM,
        format => format,
    };
    if ![DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM].contains(&format) {
        return Err(format!("no photo is made of format {}", format.0));
    }
    let bright = shot.hdr_paper_white.map(light);
    Ok(move |t: &[u8]| match format {
        DXGI_FORMAT_B8G8R8A8_UNORM => [t[2], t[1], t[0]],
        DXGI_FORMAT_R10G10B10A2_UNORM => match &bright {
            Some(light) => ordinary(ten(t).map(|c| light[c as usize])),
            None => ten(t).map(|c| ((c * 255 + 511) / 1023) as u8),
        },
        _ => [t[0], t[1], t[2]],
    })
}

fn jpeg(shot: &Shot) -> Result<Vec<u8>, String> {
    let texel = seen(shot)?;
    let texels: Vec<u8> = rows(shot)?.flat_map(|row| row.chunks_exact(4)).flat_map(|t| {
        let [r, g, b] = texel(t);
        [b, g, r]
    }).collect();
    coded::jpeg(shot.size, &texels)
}

/// The light itself, where one is 80 nits, as Windows has it in its own pictures of such a screen.
fn hdr(shot: &Shot) -> Result<Vec<u8>, String> {
    if shot.hdr_paper_white.is_none() || shot.format != DXGI_FORMAT_R10G10B10A2_UNORM {
        return Err("the screen is not in HDR".into());
    }
    let light = light(80.0);
    let one = half(1.0).to_le_bytes();
    let mut texels = Vec::with_capacity(8 * shot.size[0] as usize * shot.size[1] as usize);
    for t in rows(shot)?.flat_map(|row| row.chunks_exact(4)) {
        for c in narrower(ten(t).map(|c| light[c as usize])) {
            texels.extend(half(c).to_le_bytes());
        }
        texels.extend(one);
    }
    coded::jpeg_xr(shot.size, &texels)
}

/// The nearest half float. (There are none here that are too large for one.)
fn half(v: f32) -> u16 {
    let sign = (v.to_bits() >> 16 & 0x8000) as u16;
    let v = v.abs().min(65_504.0);
    const LEAST: f32 = 1.0 / 16_384.0;
    // (Below the least ordinary one they lie evenly.)
    if v < LEAST { sign | (v * 16_777_216.0).round() as u16 } else { sign | ((v.to_bits() + 0x1000 >> 13) - (112 << 10)) as u16 }
}

/// BT.2020's colours in BT.709's, where what those do not have is below nought or above the rest.
fn narrower([r, g, b]: [f32; 3]) -> [f32; 3] {
    [
        1.660_491 * r - 0.587_641 * g - 0.072_850 * b,
        -0.124_550 * r + 1.132_900 * g - 0.008_349 * b,
        -0.018_151 * r - 0.100_579 * g + 1.118_730 * b,
    ]
}

/// How much light each value of a screen in HDR stands for, where one is white: `white` nits.
fn light(white: f32) -> [f32; 1024] {
    std::array::from_fn(|i| {
        let p = (i as f32 / 1023.0).powf(1.0 / 78.84375);
        ((p - 0.8359375).max(0.0) / (18.851_563 - 18.6875 * p)).powf(1.0 / 0.1593017578125) * (10_000.0 / white)
    })
}

/// A colour of a screen in HDR for an ordinary one. What is brighter than white keeps its hue and some of its steps, as in a PNG
/// ([`Shot::png`]).
fn ordinary(light: [f32; 3]) -> [u8; 3] {
    let c = narrower(light);
    let most = c[0].max(c[1]).max(c[2]);
    const KNEE: f32 = 0.75;
    let scale = if most > KNEE { (1.0 - (1.0 - KNEE).powi(2) / (most + 1.0 - 2.0 * KNEE)) / most } else { 1.0 };
    c.map(|c| {
        let c = (c * scale).clamp(0.0, 1.0);
        let c = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(format: DXGI_FORMAT, rows: Vec<u8>) -> Shot {
        Shot { size: [2, 1], format, pitch: 256, rows, hdr_paper_white: None }
    }

    #[test]
    fn a_bright_screen_s_picture_is_neither_dark_nor_burnt_out() {
        // On such a screen white at 200 nits is 0.5791 of the way up.
        let light = light(200.0);
        assert!((light[592] - 1.0).abs() < 0.02, "{}", light[592]);
        assert_eq!(ordinary([0.0; 3]), [0; 3]);
        // Up to three quarters of white nothing changes; above it brighter stays brighter.
        assert_eq!(ordinary([0.5; 3]), [188; 3]);
        let above = [1.0, 2.0, 4.0, 8.0].map(|l| ordinary([l; 3])[0]);
        assert!(above.is_sorted_by(|a, b| a < b) && above[0] > 225, "{above:?}");
    }

    #[test]
    fn a_half_float_is_the_nearest_one() {
        for (v, is) in [(0.0, 0), (1.0, 0x3C00), (-2.0, 0xC000), (125.0, 0x57D0), (65_504.0, 0x7BFF), (1e9, 0x7BFF), (1.0 / 16_384.0, 0x0400), (1.0 / 16_777_216.0, 1), (0.1, 0x2E66)] {
            assert_eq!(half(v), is, "{v}");
        }
    }

    /// Bands of a colour each, 16 texels wide, so that what lies in their middle is not blended.
    fn bands(format: DXGI_FORMAT, hdr_paper_white: Option<f32>, colours: &[[u8; 4]]) -> Shot {
        let row: Vec<u8> = colours.iter().flat_map(|c| c.repeat(16)).chain([0xEE; 12]).collect();
        Shot { size: [16 * colours.len() as u32, 32], format, pitch: row.len(), rows: row.repeat(32), hdr_paper_white }
    }

    #[test]
    fn a_jpeg_has_the_same_colours_as_the_png() {
        use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR};
        let shot = bands(DXGI_FORMAT_R8G8B8A8_UNORM, None, &[[230, 20, 40, 255], [10, 200, 90, 255], [255; 4], [0, 0, 0, 255]]);
        let (file, kind) = written(&shot, Kind::Jpeg).unwrap();
        assert_eq!(kind, Kind::Jpeg);
        let (size, form, texels) = coded::opened(&file, &GUID_WICPixelFormat24bppBGR, 3);
        assert_eq!((size, form), ([64, 32], GUID_ContainerFormatJpeg));
        for (band, is) in [[40, 20, 230], [90, 200, 10], [255; 3], [0; 3]].into_iter().enumerate() {
            let at = 3 * (16 * 64 + 16 * band + 8);
            assert!(texels[at..at + 3].iter().zip(is).all(|(&a, b): (&u8, i32)| (i32::from(a) - b).abs() <= 3), "{band}: {:?}", &texels[at..at + 3]);
        }
    }

    #[test]
    fn a_photo_in_hdr_keeps_the_light_of_the_screen() {
        use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatWmp, GUID_WICPixelFormat128bppRGBAFloat};
        // 200 nits, 1000 nits, black.
        let grey = |v: u32| (v | v << 10 | v << 20 | 3 << 30).to_le_bytes();
        let shot = bands(DXGI_FORMAT_R10G10B10A2_UNORM, Some(200.0), &[grey(592), grey(769), grey(0)]);
        let (file, kind) = written(&shot, Kind::Hdr).unwrap();
        assert_eq!(kind, Kind::Hdr);
        let (size, form, texels) = coded::opened(&file, &GUID_WICPixelFormat128bppRGBAFloat, 16);
        assert_eq!((size, form), ([48, 32], GUID_ContainerFormatWmp));
        for (band, nits) in [200.0, 1000.0, 0.0_f32].into_iter().enumerate() {
            for c in 0..3 {
                let at = 16 * (16 * 48 + 16 * band + 8) + 4 * c;
                let light = 80.0 * f32::from_le_bytes(texels[at..at + 4].try_into().unwrap());
                assert!((light - nits).abs() <= 0.03 * nits + 0.5, "{nits} nits are {light}");
            }
        }
    }

    #[test]
    fn without_hdr_a_photo_in_hdr_is_a_png() {
        let shot = of(DXGI_FORMAT_R8G8B8A8_UNORM, vec![10, 20, 30, 255, 200, 5, 90, 255]);
        let (file, kind) = written(&shot, Kind::Hdr).unwrap();
        assert_eq!((kind, &file), (Kind::Png, &shot.png().unwrap()));
        assert!(file.starts_with(b"\x89PNG"));
    }

    #[test]
    fn what_cannot_be_a_photo_is_said() {
        for kind in Kind::ALL {
            assert!(written(&of(DXGI_FORMAT_R32G32B32A32_FLOAT, vec![0; 32]), kind).is_err());
            assert!(written(&of(DXGI_FORMAT_R8G8B8A8_UNORM, vec![0; 5]), kind).is_err());
        }
    }

    #[test]
    fn what_was_chosen_last_is_known_again() {
        let folder = std::env::temp_dir().join(format!("larp-studio-kind-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(remembered(&folder), Kind::Png);
        for (text, kind) in [("jpg", Kind::Jpeg), ("jxr\r\n", Kind::Hdr), ("png", Kind::Png), ("bmp", Kind::Png)] {
            std::fs::write(folder.join(REMEMBERED), text).unwrap();
            assert_eq!(remembered(&folder), kind);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
