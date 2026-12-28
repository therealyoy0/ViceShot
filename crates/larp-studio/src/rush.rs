//! The pictures it takes to have the world go past a car that stays sharp (`shaders/studio.hlsl`): how near everything is and what of it is the car,
//! the nearest thing around and the nearest that comes by, and the scene as a camera on the car would take it. They are there while that is set.
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::soft::Set;

/// How near everything is, marked; the nearest around; the nearest that comes by; the scene; how near it is before it is marked, twice;
/// the car with what it mirrors drawn out, if that is known; and the scene without the edges of what is right beside.
pub(crate) const PICTURES: usize = 8;
pub(crate) const FORMATS: [DXGI_FORMAT; PICTURES] = [
    DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_FLOAT,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT,
];
/// So many texels of the depth, wide and high, have one of the nearest thing (`TILE` in the program).
const TILE: u32 = 16;

pub(crate) struct Rush {
    /// The size of the picture, and of the depth, they were made for, and whether for a car that mirrors.
    pub(crate) of: ([[u32; 2]; 2], bool),
    pub(crate) sizes: [[u32; 2]; PICTURES],
    pub(crate) set: Set,
}

impl Rush {
    pub(crate) fn new(device: &ID3D12Device, of: ([[u32; 2]; 2], bool)) -> Result<Rush, String> {
        let ([picture, depth], mirrors) = of;
        let tiles = depth.map(|n| n.div_ceil(TILE).max(1));
        let sizes = [depth, tiles, tiles, picture, depth, depth, if mirrors { picture } else { [1; 2] }, depth];
        Ok(Rush { of, sizes, set: Set::new(device, &[0, 1, 2, 3, 4, 5, 6, 7].map(|i| (sizes[i], FORMATS[i])))? })
    }
}
