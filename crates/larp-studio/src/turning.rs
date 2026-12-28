//! What the picture's program needs for the wheels that turn in a photo, and for the world that goes past the car (`shaders/studio.hlsl`): the scene's
//! depth, to know what belongs to a wheel or the car and what stands before it, and both as the scene's own camera has them.
//!
//! The depth is a copy of the one the upscaler got for this very frame, in a format a program can read.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use larp_gpu::studio::Depth as Frame;

use crate::draw::{texture, turn};
use crate::wheels::{Car, Wheel};

const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
/// The state the frame's own copy rests in.
const ITS_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// Wheels farther away than this are too small to matter (metres).
const FAR: f32 = 80.0;
/// A car slower than this stands (metres a second).
const STANDS: f32 = 0.5;
/// What a car may have beyond its model's box (metres): to its sides, before and behind it, and above it. (Mirrors, wings, a rider's head.)
const BEYOND: [f32; 3] = [0.2, 0.25, 0.9];
/// What is lower than this above the road is the road (metres), and how far down a tyre meets it, in its reaches: it gives way under the weight.
const LOW: f32 = 0.07;
const GIVES_WAY: f32 = 0.96;

/// How many the log named last, and one.
static SAID: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Depth {
    pub(crate) texture: ID3D12Resource,
    /// How a program reads it.
    pub(crate) format: DXGI_FORMAT,
    of: (u64, u32, i32),
}

/// For a depth format: one that holds the same without saying what it is, and the one to read it with.
fn formats(depth: DXGI_FORMAT) -> Option<(DXGI_FORMAT, DXGI_FORMAT)> {
    match depth {
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT | DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS => {
            Some((DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS))
        }
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT | DXGI_FORMAT_R32_FLOAT => Some((DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_FLOAT)),
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_D16_UNORM | DXGI_FORMAT_R16_UNORM => Some((DXGI_FORMAT_R16_TYPELESS, DXGI_FORMAT_R16_UNORM)),
        _ => None,
    }
}

#[derive(Clone)]
pub(crate) struct Turning {
    pub(crate) depth: Arc<Depth>,
    /// The part of the depth that is used.
    pub(crate) size: [u32; 2],
    /// How far off its place all of it is, in its texels.
    pub(crate) jitter: [f32; 2],
    /// The camera's projection, two for the sides and two for the depth.
    pub(crate) view: [f32; 4],
    /// What is up for the car, as the camera has it.
    pub(crate) up: [f32; 3],
    /// Middle and reach, axle and width: to the right, up, and behind the camera.
    pub(crate) wheels: Vec<[f32; 8]>,
    pub(crate) past: Option<Past>,
    /// The axes of the world, as the camera has them.
    pub(crate) axes: [[f32; 3]; 3],
}

/// The world as it goes past a car, all of it as the camera has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Past {
    /// How far the car goes while the picture is taken.
    pub(crate) by: [f32; 3],
    /// How far a wheel turns meanwhile (radians), if it has any.
    pub(crate) turns: f32,
    /// The middle of the room it takes. Then its right, its front and its roof: one, as long as they are multiplied with the way there; and how much
    /// of that is its model's box.
    pub(crate) middle: [f32; 3],
    pub(crate) sides: [[f32; 4]; 3],
    /// What is up from the road, and how high the lowest of a car is by that.
    pub(crate) road: [f32; 4],
}

impl Turning {
    /// Nothing without a wheel before the camera, if the world does not go past. `taken`: for how long the picture is taken, in seconds. `stands`: the
    /// car's room is wanted even if nothing goes past it. `kept`: the one of the frame before, whose texture serves again.
    pub(crate) fn of(
        device: &ID3D12Device, frame: &Frame, car: &Car, taken: f32, stands: bool, kept: &mut Option<Arc<Depth>>,
    ) -> Result<Option<Turning>, String> {
        let (wheels, there) = (&car.wheels[..], car.wheels.len());
        let past = past(car, taken, stands, &frame.to_world);
        let (wheels, up) = (seen(wheels, &frame.to_world), above(wheels, &frame.to_world));
        if SAID.swap(wheels.len() + 1, Relaxed) != wheels.len() + 1 {
            let (at, size) = (frame.to_world[3], frame.size);
            tracing::info!("photo studio: {} of {there} wheels are before the camera, which is at {at:?}: {wheels:?}; depth of {size:?}", wheels.len());
        }
        if wheels.is_empty() && past.is_none() {
            return Ok(None);
        }
        // SAFETY: a plain query.
        let mut desc = unsafe { frame.texture.GetDesc() };
        let of = (desc.Width, desc.Height, desc.Format.0);
        // (The lists that still have the other one keep it.)
        kept.take_if(|depth| depth.of != of);
        let depth = match kept {
            Some(depth) => depth.clone(),
            None => {
                let (holds, format) = formats(desc.Format).ok_or_else(|| format!("depth of format {} is not read", desc.Format.0))?;
                (desc.Format, desc.Flags, desc.Alignment) = (holds, D3D12_RESOURCE_FLAG_NONE, 0);
                kept.insert(Arc::new(Depth { texture: texture(device, &desc, REST)?, format, of })).clone()
            }
        };
        Ok(Some(Turning { depth, size: frame.size, jitter: frame.jitter, view: projection(&frame.to_clip), up, wheels, past, axes: axes(&frame.to_world) }))
    }

    /// Takes over the frame's depth.
    ///
    /// # Safety
    /// An open list; both live until it has run.
    pub(crate) unsafe fn take(&self, list: &ID3D12GraphicsCommandList, from: &ID3D12Resource) {
        // SAFETY: the caller's; both are at rest between lists, and of one kind.
        unsafe {
            turn(list, &self.depth.texture, REST, D3D12_RESOURCE_STATE_COPY_DEST);
            turn(list, from, ITS_REST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            list.CopyResource(&self.depth.texture, from);
            turn(list, from, D3D12_RESOURCE_STATE_COPY_SOURCE, ITS_REST);
            turn(list, &self.depth.texture, D3D12_RESOURCE_STATE_COPY_DEST, REST);
        }
    }
}

/// The camera's, its rows right, up, back and where it stands; and its projection. (Rows and a matrix to their right.)
type Matrix = [[f64; 4]; 4];

/// Two for the sides and two for the depth.
fn projection(c: &Matrix) -> [f32; 4] {
    [c[0][0], c[1][1], c[2][2], c[3][2]].map(|n| n as f32)
}

/// A direction in the world as the camera has it.
fn to_camera(m: &Matrix, v: [f64; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| (m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]) as f32)
}

fn axes(m: &Matrix) -> [[f32; 3]; 3] {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| to_camera(m, axis))
}

/// What is up for the car these wheels are of.
fn above(wheels: &[Wheel], view: &Matrix) -> [f32; 3] {
    to_camera(view, wheels.first().map_or([0.0, 0.0, 1.0], |w| w.up.map(f64::from)))
}

/// The wheels before the camera, as it has them. (Both are in the world: the two agreed to the millimetre in the game, 28 Dec.)
fn seen(wheels: &[Wheel], m: &Matrix) -> Vec<[f32; 8]> {
    let one = |w: &Wheel| {
        let from = [0, 1, 2].map(|n| f64::from(w.middle[n]) - m[3][n]);
        let ([x, y, z], [ax, ay, az]) = (to_camera(m, from), to_camera(m, w.axle.map(f64::from)));
        (z < -w.reach && z > -FAR).then_some([x, y, z, w.reach, ax, ay, az, w.wide])
    };
    wheels.iter().filter_map(one).take(4).collect()
}

/// What is up from the plane these places are in, around their `middle`: `up` itself, if they are too few or too close to say, or say it lies on its side.
fn across(all: &[[f64; 3]], middle: [f64; 3], up: [f64; 3]) -> [f64; 3] {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut sum = [0.0; 3];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let (a, b) = ([0, 1, 2].map(|n| a[n] - middle[n]), [0, 1, 2].map(|n| b[n] - middle[n]));
            let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let side = dot(c, up).signum();
            sum = [0, 1, 2].map(|n| sum[n] + side * c[n]);
        }
    }
    let long = dot(sum, sum).sqrt();
    // (A square metre, and a slope of a quarter.)
    if long < 1.0 || dot(sum, up) < 0.97 * long { up } else { sum.map(|n| n / long) }
}

/// How the world goes past `car` in so many seconds, for the camera `m`. Nothing for a car whose room is not known, or one that stands: with `stands`
/// the world goes nowhere then.
fn past(car: &Car, taken: f32, stands: bool, m: &Matrix) -> Option<Past> {
    let body = car.body?;
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let goes = car.goes.map(f64::from);
    let fast = dot(goes, goes).sqrt() as f32;
    let (goes, fast) = match (STANDS..500.0).contains(&fast) && taken > 0.0 {
        true => (goes, fast),
        false if stands => ([0.0; 3], 0.0),
        false => return None,
    };
    let from = |place: [f32; 3]| [0, 1, 2].map(|n| f64::from(place[n]) - m[3][n]);
    let all = [body.to_side, body.to_front, body.to_roof];
    let sides = [0, 1, 2].map(|i| {
        let side = all[i].map(f64::from);
        let long = dot(side, side).sqrt();
        let to_end = long + f64::from(BEYOND[i]);
        let [x, y, z] = to_camera(m, side.map(|n| n / long / to_end));
        [x, y, z, (long / to_end) as f32]
    });
    // The road is below its wheels, or below the car if it has none.
    let (up, low) = match car.wheels.first() {
        Some(wheel) => {
            let up = wheel.up.map(f64::from);
            let many = car.wheels.len() as f64;
            let on_it: Vec<[f64; 3]> = car.wheels.iter().map(|w| {
                let middle = from(w.middle);
                [0, 1, 2].map(|n| middle[n] - up[n] * f64::from(GIVES_WAY * w.reach))
            }).collect();
            let middle = [0, 1, 2].map(|n| on_it.iter().map(|p| p[n]).sum::<f64>() / many);
            let up = across(&on_it, middle, up);
            (up, dot(up, middle))
        }
        None => {
            let roof = body.to_roof.map(f64::from);
            let long = dot(roof, roof).sqrt();
            let up = roof.map(|n| n / long);
            (up, dot(up, from(body.middle)) - long)
        }
    };
    let [x, y, z] = to_camera(m, up);
    Some(Past {
        by: to_camera(m, goes).map(|n| n * taken),
        turns: car.wheels.first().map_or(0.0, |w| fast * taken / w.reach),
        middle: to_camera(m, from(body.middle)),
        sides,
        road: [x, y, z, low as f32 + LOW],
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A camera at `at` that looks along the world's y axis, and its projection of a depth that is one at the near plane.
    pub(crate) fn looks_ahead(at: [f64; 3], aspect: f64) -> [Matrix; 2] {
        let (near, far, tan) = (0.1f64, 1000.0f64, 0.5f64);
        let to_world = [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 0.0], [at[0], at[1], at[2], 1.0]];
        let (a, b) = (near / (far - near), near * far / (far - near));
        let to_clip = [[1.0 / (tan * aspect), 0.0, 0.0, 0.0], [0.0, 1.0 / tan, 0.0, 0.0], [0.0, 0.0, a, -1.0], [0.0, 0.0, b, 0.0]];
        [to_world, to_clip]
    }

    /// What `view` has of `wheels`, with a depth that is there already.
    pub(crate) fn of(depth: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2], [world, clip]: &[Matrix; 2], wheels: &[Wheel]) -> Turning {
        let depth = Arc::new(Depth { texture: depth.clone(), format, of: (0, 0, 0) });
        Turning { depth, size, jitter: [0.0; 2], view: projection(clip), up: above(wheels, world), wheels: seen(wheels, world), past: None, axes: axes(world) }
    }

    /// The same with the world going past `car` for so many seconds.
    pub(crate) fn past_it(depth: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2], view: &[Matrix; 2], car: &Car, taken: f32) -> Turning {
        Turning { past: past(car, taken, true, &view[0]), ..of(depth, format, size, view, &car.wheels) }
    }

    /// A depth texture as the engine's, `depth` everywhere, at rest as a frame's copy is.
    pub(crate) fn cleared(gpu: &crate::testgpu::Gpu, [width, height]: [u32; 2], format: DXGI_FORMAT, depth: f32) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width.into(),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            ..Default::default()
        };
        let made = texture(&gpu.device, &desc, D3D12_RESOURCE_STATE_DEPTH_WRITE).unwrap();
        let heap = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV, NumDescriptors: 1, ..Default::default() };
        let wide = matches!(format, DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT);
        let view = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: if wide { DXGI_FORMAT_D32_FLOAT_S8X24_UINT } else { DXGI_FORMAT_D32_FLOAT },
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        // SAFETY: plain creations, and a list that has run before they go.
        unsafe {
            let views: ID3D12DescriptorHeap = gpu.device.CreateDescriptorHeap(&heap).unwrap();
            let at = views.GetCPUDescriptorHandleForHeapStart();
            gpu.device.CreateDepthStencilView(&made, Some(&view), at);
            gpu.run(|list| {
                list.ClearDepthStencilView(at, D3D12_CLEAR_FLAG_DEPTH, depth, 0, None);
                turn(list, &made, D3D12_RESOURCE_STATE_DEPTH_WRITE, ITS_REST);
            });
        }
        made
    }

    #[test]
    fn wheels_are_where_the_camera_sees_them() {
        let [view, _] = looks_ahead([1000.0, -2000.0, 50.0], 1.5);
        let wheel = |middle| Wheel { middle, reach: 0.35, axle: [0.0, 1.0, 0.0], wide: 0.25, up: [0.0, 0.0, 1.0] };
        // Two metres to the right, five ahead, one down.
        let found = seen(&[wheel([1002.0, -1995.0, 49.0])], &view);
        assert_eq!(found, [[2.0, -1.0, -5.0, 0.35, 0.0, 0.0, -1.0, 0.25]]);
        assert_eq!(above(&[wheel([0.0; 3])], &view), [0.0, 1.0, 0.0]);
        // Behind it, in it, and far away.
        for y in [-2005.0, -1999.9, -1900.0] {
            assert!(seen(&[wheel([1000.0, y, 50.0])], &view).is_empty(), "{y}");
        }
        assert_eq!(seen(&[wheel([1000.0, -1995.0, 50.0]); 6], &view).len(), 4);
    }

    #[test]
    fn the_world_goes_past_a_car_that_goes() {
        use crate::wheels::Body;
        let [view, _] = looks_ahead([1000.0, -2000.0, 50.0], 1.5);
        // Five metres ahead and one below the camera; it goes to the camera's right. (Its front is there, and its right side is towards the camera.)
        let body = Body { middle: [1000.0, -1995.0, 49.0], to_side: [0.0, -0.8, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.6] };
        let wheel = |x: f32, y: f32| Wheel { middle: [x, y, 48.6], reach: 0.5, axle: [0.0, 1.0, 0.0], wide: 0.25, up: [0.0, 0.0, 1.0] };
        let wheels = vec![wheel(1001.0, -1994.0), wheel(1001.0, -1996.0), wheel(999.0, -1994.0), wheel(999.0, -1996.0)];
        let car = Car { wheels, goes: [30.0, 0.0, 0.0], body: Some(body) };
        let close = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        let is = past(&car, 0.02, false, &view).unwrap();
        assert!(close(&is.by, &[0.6, 0.0, 0.0]) && close(&[is.turns], &[1.2]) && close(&is.middle, &[0.0, -1.0, -5.0]), "{is:?}");
        // Its side is a metre from its middle, with what a car may have beyond it.
        assert!(close(&is.sides[0], &[0.0, 0.0, 1.0, 0.8]) && close(&is.sides[1], &[1.0 / 2.25, 0.0, 0.0, 2.0 / 2.25]), "{is:?}");
        assert!(close(&is.sides[2], &[0.0, 1.0 / 1.5, 0.0, 0.6 / 1.5]), "{is:?}");
        // The road is 48 centimetres below the wheels' middles, that is 1.88 below the camera; the car begins seven above.
        assert!(close(&is.road, &[0.0, 1.0, 0.0, -1.81]), "{is:?}");
        // Without wheels it is where the car ends.
        assert!(close(&past(&Car { wheels: Vec::new(), ..car.clone() }, 0.02, false, &view).unwrap().road, &[0.0, 1.0, 0.0, -1.53]));
        // One that stands, one that is mad, one whose room is not known, and a picture that takes no time.
        for goes in [[0.3, 0.0, 0.0], [0.0; 3], [f32::NAN, 0.0, 0.0], [9e9, 0.0, 0.0]] {
            let stands = Car { goes, ..car.clone() };
            assert_eq!(past(&stands, 0.02, false, &view), None, "{goes:?}");
            // Its room is known all the same, and nothing goes past it.
            assert_eq!(past(&stands, 0.02, true, &view).unwrap(), Past { by: [0.0; 3], turns: 0.0, ..is.clone() }, "{goes:?}");
        }
        for stands in [false, true] {
            assert_eq!(past(&Car { body: None, ..car.clone() }, 0.02, stands, &view), None);
        }
        assert_eq!(past(&car, 0.0, false, &view), None);
        assert_eq!(past(&car, 0.0, true, &view).unwrap(), Past { by: [0.0; 3], turns: 0.0, ..is });
    }

    #[test]
    fn every_way_to_say_a_depth_is_read_as_one_number() {
        for of in [DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D16_UNORM] {
            assert!(formats(of).is_some());
        }
        assert!(formats(DXGI_FORMAT_R8G8B8A8_UNORM).is_none());
    }

    /// On a slope the road is what the wheels stand on, not what the car's own up says; with too few of them it stays that.
    #[test]
    fn the_road_is_the_plane_that_the_wheels_stand_on() {
        let up = [0.0, 0.0, 1.0];
        let slope = |x: f64, y: f64| [x, y, 0.1 * x];
        let four = [slope(1.4, 0.8), slope(1.4, -0.8), slope(-1.4, 0.8), slope(-1.4, -0.8)];
        let is = across(&four, [0.0; 3], up);
        let long = 1.01f64.sqrt();
        for (a, b) in is.iter().zip([-0.1 / long, 0.0, 1.0 / long]) {
            assert!((a - b).abs() < 1e-9, "{is:?}");
        }
        // Whichever way round they are.
        let mut other = four;
        other.reverse();
        assert!(across(&other, [0.0; 3], up).iter().zip(is).all(|(a, b)| (a - b).abs() < 1e-9));
        // Two of them, or four that would lay it on its side.
        assert_eq!(across(&four[..2], slope(1.4, 0.0), up), up);
        assert_eq!(across(&four.map(|p| [p[0], p[2], p[1]]), [0.0; 3], up), up);
    }
}
