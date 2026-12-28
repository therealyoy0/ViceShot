//! Smaller pictures of the scene, for what looks at a texel's neighbours: the photo studio's second blur, the glow of a film and clearer details
//! (`shaders/studio.hlsl`). They are there while one of those is set, and go when the card is through with the last frame that had them.
use std::ops::Range;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::draw::{err, texture, turn};

/// Light, which goes far above white.
pub(crate) const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
pub(crate) const PICTURES: usize = 5;
/// The scene; that one blurred, and its bright light, with how bright it is around; its lights drawn out a little, and all the way.
pub(crate) const SCENE: Range<usize> = 0..1;
pub(crate) const BLURRED: Range<usize> = 1..3;
pub(crate) const NEAR_STREAK: Range<usize> = 3..4;
pub(crate) const STREAK: Range<usize> = 4..5;
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;

pub(crate) struct Soft {
    /// The picture's size they were made for.
    pub(crate) of: [u32; 2],
    pub(crate) size: [u32; 2],
    pub(crate) set: Set,
}

impl Soft {
    pub(crate) fn new(device: &ID3D12Device, of: [u32; 2]) -> Result<Soft, String> {
        // (As `little_size` in the program.)
        let size = of.map(|n| n.div_ceil(4).max(1));
        Ok(Soft { of, size, set: Set::new(device, &[(size, FORMAT); PICTURES])? })
    }
}

/// Pictures that programs draw into, and read before and after.
pub(crate) struct Set {
    pub(crate) all: Vec<ID3D12Resource>,
    targets: Vec<D3D12_CPU_DESCRIPTOR_HANDLE>,
    _views: ID3D12DescriptorHeap,
}

impl Set {
    /// One of each size and format.
    pub(crate) fn new(device: &ID3D12Device, each: &[([u32; 2], DXGI_FORMAT)]) -> Result<Set, String> {
        let heap = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: each.len() as u32, ..Default::default() };
        // SAFETY: plain creations; as many views as the heap has room for.
        unsafe {
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&heap).map_err(err("views of the smaller pictures"))?;
            let first = views.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let (mut all, mut targets) = (Vec::new(), Vec::new());
            for (i, &([width, height], format)) in each.iter().enumerate() {
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: width.into(),
                    Height: height,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ..Default::default()
                };
                let made = texture(device, &desc, REST)?;
                let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + step * i };
                device.CreateRenderTargetView(&made, None, at);
                all.push(made);
                targets.push(at);
            }
            Ok(Set { all, targets, _views: views })
        }
    }

    /// `draw` fills these of the pictures, which programs read before and after.
    ///
    /// # Safety
    /// An open list; the pictures live until it has run.
    pub(crate) unsafe fn fill(&self, list: &ID3D12GraphicsCommandList, which: Range<usize>, draw: impl FnOnce()) {
        let targets = &self.targets[which.clone()];
        // SAFETY: the caller's.
        unsafe {
            self.all[which.clone()].iter().for_each(|t| turn(list, t, REST, D3D12_RESOURCE_STATE_RENDER_TARGET));
            list.OMSetRenderTargets(targets.len() as u32, Some(targets.as_ptr()), false, None);
            draw();
            self.all[which].iter().for_each(|t| turn(list, t, D3D12_RESOURCE_STATE_RENDER_TARGET, REST));
        }
    }
}
