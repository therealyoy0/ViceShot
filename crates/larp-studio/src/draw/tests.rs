//! What the programs make of a picture, on the card.
use crate::testgpu::{Gpu, committed, one_at_a_time};
use crate::{turning, wheels};


use super::*;

struct Tex {
    resource: ID3D12Resource,
    format: DXGI_FORMAT,
}

struct Shot {
    pitch: usize,
    rows: Vec<u8>,
}

/// A texture with these texels of four bytes, which programs can read.
fn texture(gpu: &Gpu, [width, height]: [u32; 2], format: DXGI_FORMAT, texel: impl Fn(u32, u32) -> u32) -> Tex {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let resource = super::texture(&gpu.device, &desc, D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
    let pitch = (width * 4).next_multiple_of(256);
    let from = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, u64::from(pitch * height));
    // SAFETY: rows inside the buffer, a copy of all of them, run before the buffer goes.
    unsafe {
        let mut p = std::ptr::null_mut();
        from.Map(0, None, Some(&mut p)).unwrap();
        for y in 0..height {
            for x in 0..width {
                p.cast::<u8>().add((pitch * y) as usize).cast::<u32>().add(x as usize).write(texel(x, y));
            }
        }
        gpu.run(|list| {
            list.CopyTextureRegion(&whole(&resource), 0, 0, 0, &rows(&from, format, [width, height], pitch), None);
            turn(list, &resource, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        });
    }
    Tex { resource, format }
}

/// The same with texels of so many bytes.
fn wide_texels(gpu: &Gpu, [width, height]: [u32; 2], format: DXGI_FORMAT, bytes: usize, texel: impl Fn(u32, u32) -> Vec<u8>) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let resource = super::texture(&gpu.device, &desc, D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
    let pitch = (width * bytes as u32).next_multiple_of(256);
    let from = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, u64::from(pitch * height));
    // SAFETY: rows inside the buffer, a copy of all of them, run before the buffer goes.
    unsafe {
        let mut p = std::ptr::null_mut();
        from.Map(0, None, Some(&mut p)).unwrap();
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            let is = texel(x, y);
            assert_eq!(is.len(), bytes);
            p.cast::<u8>().add((pitch * y) as usize + bytes * x as usize).copy_from_nonoverlapping(is.as_ptr(), bytes);
        }
        gpu.run(|list| {
            list.CopyTextureRegion(&whole(&resource), 0, 0, 0, &rows(&from, format, [width, height], pitch), None);
            turn(list, &resource, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_ALL_SHADER_RESOURCE);
        });
    }
    resource
}

/// All of a texture, and rows of a buffer, as a copy has them. (A borrowed pointer each, which nobody releases.)
fn whole(texture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as said.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}

fn rows(buffer: &ID3D12Resource, format: DXGI_FORMAT, [width, height]: [u32; 2], pitch: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    let footprint = D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: width, Height: height, Depth: 1, RowPitch: pitch };
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: as said.
        pResource: unsafe { std::mem::transmute_copy(buffer) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 0, Footprint: footprint } },
    }
}

/// Draws pictures of `size` into one of `format`, with one pass after the other, as presents do. White is so many nits bright, or nought.
fn draw_with(gpu: &Gpu, format: DXGI_FORMAT, size: [u32; 2], turning: Option<Turning>) -> impl FnMut(f32, &Tex, Look) -> Shot + use<'_> {
    draw_mirrors(gpu, format, size, turning, None)
}

/// The same with what is known of what mirrors.
fn draw_mirrors(gpu: &Gpu, format: DXGI_FORMAT, size: [u32; 2], turning: Option<Turning>, mirrors: Option<Mirrors>) -> impl FnMut(f32, &Tex, Look) -> Shot + use<'_> {
    let mut draw = draw_each(gpu, format, size);
    move |white, tex, look| draw(white, tex, look, turning.as_ref(), mirrors.as_ref())
}

/// One picture after the other, each with a depth of its own.
fn draw_each(gpu: &Gpu, format: DXGI_FORMAT, size: [u32; 2]) -> impl FnMut(f32, &Tex, Look, Option<&Turning>, Option<&Mirrors>) -> Shot + use<'_> {
    let mut pass = Pass::new(&gpu.device).unwrap();
    let render = D3D12_RESOURCE_STATE_RENDER_TARGET;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    };
    let target = super::texture(&gpu.device, &desc, render).unwrap();
    let pitch = (size[0] * 4).next_multiple_of(256);
    let to = committed(&gpu.device, D3D12_HEAP_TYPE_READBACK, u64::from(pitch * size[1]));
    move |white, tex, look, turning, mirrors| {
        let mut held = None;
        gpu.run(|list| {
            let scene = Scene {
                device: &gpu.device,
                list,
                picture: &tex.resource,
                view: tex.format,
                linear: tex.format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
                target: &target,
                format,
                size,
                white,
                depth: None,
                mirrors,
            };
            held = Some(pass.draw(&scene, &look, turning.cloned()).unwrap());
            // SAFETY: an open list, and textures that live until it has run.
            unsafe {
                turn(list, &target, render, D3D12_RESOURCE_STATE_COPY_SOURCE);
                list.CopyTextureRegion(&rows(&to, format, size, pitch), 0, 0, 0, &whole(&target), None);
                turn(list, &target, D3D12_RESOURCE_STATE_COPY_SOURCE, render);
            }
        });
        drop(held);
        let mut p = std::ptr::null_mut();
        // SAFETY: the copy has run; read within the buffer's size.
        let rows = unsafe {
            to.Map(0, None, Some(&mut p)).unwrap();
            let rows = std::slice::from_raw_parts(p.cast::<u8>(), (pitch * size[1]) as usize).to_vec();
            to.Unmap(0, None);
            rows
        };
        assert_eq!(gpu.complaints(), [""; 0]);
        Shot { pitch: pitch as usize, rows }
    }
}

fn at(s: &Shot, x: u32, y: u32) -> u32 {
    let i = s.pitch * y as usize + 4 * x as usize;
    u32::from_le_bytes(s.rows[i..i + 4].try_into().unwrap())
}

/// Colours eight bits each, red first.
fn eight(c: u32) -> [i32; 3] {
    [c & 255, c >> 8 & 255, c >> 16 & 255].map(|c| c as i32)
}

fn ten(c: u32) -> [i32; 3] {
    [c & 1023, c >> 10 & 1023, c >> 20 & 1023].map(|c| c as i32)
}

fn near(a: [i32; 3], b: [i32; 3], by: i32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

const PLAIN: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

/// (A blur goes as far as the picture is high: a small one shows nothing of it.)
const TALL: [u32; 2] = [64, 256];
/// How much there is of each thing, once it is chosen.
const ALL_OF_IT: Look = Look {
    mood: 0, mood_strength: 1.0, clarity: 0.0, vibrance: 0.0, fade: 0.0, halo: 0.0, blur: 0, blur_strength: 1.0, level: 0.5,
    mono: 0, tones: 0, tones_strength: 1.0, streaks: 0.0, streak_colour: 0, leak: 0, leak_strength: 1.0, bokeh: 0, bars: 0.0, tape: 0.0, spin: 0.0, rush: 0.0, light: 0.0,
};

fn grey(c: [i32; 3], by: i32) -> bool {
    near(c, [c[1]; 3], by)
}

#[test]
fn what_is_set_in_the_photo_studio_changes_the_scene() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let flat = texture(&gpu, TALL, PLAIN, |_, _| 0xff40_80c0);
    let stripes = texture(&gpu, TALL, PLAIN, |x, _| if x / 2 % 2 == 0 { 0xff20_2020 } else { 0xffd0_a080 });
    let mut draw = draw_with(&gpu, PLAIN, TALL, None);
    let mut show = |under: &Tex, look: Look| draw(0.0, under, look);

    let dark = show(&flat, Look { mood: 7, ..ALL_OF_IT });
    assert!(grey(eight(at(&dark, 50, 100)), 2), "{:?}", eight(at(&dark, 50, 100)));
    // Every mood does something, and none of them half as much as all.
    let scene = [0xc0, 0x80, 0x40];
    for mood in 1..8 {
        let mut far = |strength| {
            let c = eight(at(&show(&flat, Look { mood, mood_strength: strength, ..ALL_OF_IT }), 20, 100));
            c.iter().zip(scene).map(|(a, b)| (a - b).abs()).sum::<i32>()
        };
        let (half, all) = (far(0.5), far(1.0));
        assert!(all > 6 && half < all, "mood {mood}: {half}, {all}");
    }
    // Where all is alike there is nothing to blur, to bring out, or that shines.
    for look in [
        Look { blur: 1, ..ALL_OF_IT },
        Look { blur: 2, ..ALL_OF_IT },
        Look { clarity: 1.0, ..ALL_OF_IT },
        Look { halo: 1.0, ..ALL_OF_IT },
    ] {
        let shot = show(&flat, look);
        for (x, y) in [(0, 0), (31, 128), (63, 255), (5, 40)] {
            assert!(near(eight(at(&shot, x, y)), scene, 3), "{look:?} at {x}, {y}: {:?}", eight(at(&shot, x, y)));
        }
    }
    // The sharp band is where it was put, and what is far from it runs together.
    let across = |s: &Shot, y: u32| (eight(at(s, 32, y))[0] - eight(at(s, 34, y))[0]).abs();
    let whole = 0x80 - 0x20;
    for (level, sharp, soft) in [(0.5, 128, 4), (0.1, 26, 250), (0.9, 230, 4)] {
        let shot = show(&stripes, Look { blur: 1, level, ..ALL_OF_IT });
        assert!((across(&shot, sharp) - whole).abs() <= 3, "sharp at {level}: {}", across(&shot, sharp));
        assert!(across(&shot, soft) < whole / 3, "soft at {level}: {}", across(&shot, soft));
    }
    // Black is lifted, white stays.
    let steps = texture(&gpu, TALL, PLAIN, |x, _| if x < 32 { 0xff00_0000 } else { 0xffff_ffff });
    let faded = show(&steps, Look { fade: 1.0, ..ALL_OF_IT });
    assert!(eight(at(&faded, 8, 100))[1] > 20 && eight(at(&faded, 50, 100))[1] >= 253);
    // Light runs into the dark beside it, red first.
    let [red, _, blue] = eight(at(&show(&steps, Look { halo: 1.0, ..ALL_OF_IT }), 30, 100));
    assert!(red > 30 && red > 2 * blue, "{red}, {blue}");
}

#[test]
fn the_photo_studio_s_glasses_tones_bars_and_light() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    // (Red, then blue; as bright as each other for the eye, about.)
    let two = texture(&gpu, TALL, PLAIN, |x, _| if x < 32 { 0xff20_20d0 } else { 0xffd0_2020 });
    let greys = texture(&gpu, TALL, PLAIN, |x, _| if x < 32 { 0xff38_3838 } else { 0xffd0_d0d0 });
    let mut draw = draw_with(&gpu, PLAIN, TALL, None);
    let mut show = |under: &Tex, look: Look| draw(0.0, under, look);
    for mono in 1..7 {
        let shot = show(&two, Look { mono, ..ALL_OF_IT });
        let (red, blue) = (eight(at(&shot, 10, 100)), eight(at(&shot, 50, 100)));
        assert!(grey(red, 1) && grey(blue, 1), "glass {mono}: {red:?}, {blue:?}");
        // A red glass lets red through, a blue one blue.
        assert!(mono != 2 || red[0] > blue[0] + 60, "{red:?}, {blue:?}");
        assert!(mono != 6 || blue[0] > red[0] + 60, "{red:?}, {blue:?}");
    }
    for tones in 1..6 {
        let shot = show(&greys, Look { tones, ..ALL_OF_IT });
        let (dark, light) = (eight(at(&shot, 10, 100)), eight(at(&shot, 50, 100)));
        assert!(!grey(dark, 5) && !grey(light, 5), "tones {tones}: {dark:?}, {light:?}");
        // The dark stays dark and the light light.
        assert!((dark[1] - 0x38).abs() < 20 && (light[1] - 0xd0).abs() < 20, "tones {tones}: {dark:?}, {light:?}");
    }
    let sepia = show(&two, Look { mono: 1, tones: 4, ..ALL_OF_IT });
    let [r, g, b] = eight(at(&sepia, 10, 100));
    assert!(r > g && g > b, "{r}, {g}, {b}");
    // The picture is 64 wide: two to one leaves 32 rows in the middle, and nothing outside of them.
    let shot = show(&greys, Look { bars: 2.0, ..ALL_OF_IT });
    for y in 0..256 {
        let is = eight(at(&shot, 50, y))[1];
        assert!(if (112..144).contains(&y) { is > 200 } else { is <= 1 }, "row {y}: {is}");
    }
    // Light from one side is warm there and gone on the other.
    for (leak, there, away) in [(1, [1, 100], [62, 100]), (2, [62, 100], [1, 100]), (3, [30, 2], [30, 250]), (4, [1, 2], [40, 128])] {
        let flat = texture(&gpu, TALL, PLAIN, |_, _| 0xff40_4040);
        let shot = show(&flat, Look { leak, ..ALL_OF_IT });
        let (near_it, far) = (eight(at(&shot, there[0], there[1])), eight(at(&shot, away[0], away[1])));
        assert!(near_it[0] > 0x40 + 60 && near_it[0] > near_it[2] + 20, "{leak}: {near_it:?}");
        assert!(far[0] < 0x40 + 40, "{leak}: {far:?}");
    }
    // A tape loses colours' edges and has lines, but the picture stays there.
    let taped = show(&two, Look { tape: 1.0, ..ALL_OF_IT });
    assert!(eight(at(&taped, 10, 60))[0] > 90 && eight(at(&taped, 54, 60))[2] > 90);
}

#[test]
fn small_lights_are_drawn_out_to_the_sides_and_take_the_shape_of_the_opening() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [1024, 512];
    let lamp = texture(&gpu, size, PLAIN, |x, y| if (508..516).contains(&x) && (252..260).contains(&y) { !0 } else { 0xff10_1010 });
    let sky = texture(&gpu, size, PLAIN, |_, y| if y < 256 { !0 } else { 0xff10_1010 });
    let mut draw = draw_with(&gpu, PLAIN, size, None);
    let mut show = |under: &Tex, look: Look| draw(0.0, under, look);
    let shot = show(&lamp, Look { streaks: 1.0, ..ALL_OF_IT });
    let side = eight(at(&shot, 512 + 100, 256));
    assert!(side[2] > 0x10 + 40 && side[2] > side[0] + 20, "blue beside the lamp: {side:?}");
    assert!(near(eight(at(&shot, 512, 256 + 60)), [0x10; 3], 3), "nothing below it: {:?}", eight(at(&shot, 512, 256 + 60)));
    let far = eight(at(&shot, 20, 256));
    assert!(far[2] < side[2], "{far:?}");
    // (It is one line, not one light after the other.)
    let row: Vec<i32> = (560..760).map(|x| eight(at(&shot, x, 256))[2]).collect();
    assert!(row.windows(2).all(|two| two[1] <= two[0] + 4), "{row:?}");
    let shot = show(&sky, Look { streaks: 1.0, ..ALL_OF_IT });
    for y in [300, 400, 500] {
        assert!(near(eight(at(&shot, 500, y)), [0x10; 3], 3), "a sky draws nothing out: {:?}", eight(at(&shot, 500, y)));
    }
    // The edges blur makes a lamp near the corner a disc of about fifteen texels: how much of a square around it is lit says which shape.
    let corner = texture(&gpu, size, PLAIN, |x, y| if (60..64).contains(&x) && (60..64).contains(&y) { !0 } else { 0xff10_1010 });
    let lit = |shot: &Shot| (40..84).flat_map(|y| (40..84).map(move |x| (x, y))).filter(|&(x, y)| eight(at(shot, x, y))[1] > 0x10 + 14).count();
    let mut of = |bokeh| lit(&show(&corner, Look { blur: 2, bokeh, ..ALL_OF_IT }));
    let (hexagon, octagon, star, heart) = (of(1), of(2), of(3), of(4));
    assert!(star < hexagon && hexagon <= octagon + 20 && heart > 60, "{hexagon}, {octagon}, {star}, {heart}");
    // Both stand upright: a star has one point above and two below, a heart is wide above and ends in a point.
    let mut rows = |bokeh| {
        let shot = show(&corner, Look { blur: 2, bokeh, ..ALL_OF_IT });
        (36..90).map(|y| (36..90).filter(|&x| eight(at(&shot, x, y))[1] > 0x10 + 14).count()).filter(|&wide| wide > 0).collect::<Vec<_>>()
    };
    let (star, heart) = (rows(3), rows(4));
    let widest = |rows: &[usize]| rows.iter().rposition(|wide| wide == rows.iter().max().unwrap()).unwrap() as f32 / rows.len() as f32;
    assert!(widest(&star) < 0.5 && widest(&heart) < 0.5, "{star:?}, {heart:?}");
    let third = |rows: &[usize]| [&rows[..rows.len() / 3], &rows[rows.len() - rows.len() / 3..]].map(|part| part.iter().sum::<usize>());
    let ([star_up, star_down], [heart_up, heart_down]) = (third(&star), third(&heart));
    assert!(star_up < star_down && 3 * heart_up > 4 * heart_down, "{star:?}, {heart:?}");
}

#[test]
fn a_view_that_decodes_the_scene_gives_the_same_picture() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let texel = |x: u32, y: u32| 0xff00_0000 | x << 2 | y << 8 | (255 - y) << 16;
    let (plain, decoded) = (texture(&gpu, TALL, PLAIN, texel), texture(&gpu, TALL, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, texel));
    let mut draw = draw_with(&gpu, PLAIN, TALL, None);
    for look in [Look { fade: 0.001, ..ALL_OF_IT }, Look { mood: 3, blur: 2, halo: 0.5, ..ALL_OF_IT }] {
        let (one, other) = (draw(0.0, &plain, look), draw(0.0, &decoded, look));
        for (x, y) in [(0, 0), (5, 200), (31, 128), (63, 255), (40, 3)] {
            let (one, other) = (eight(at(&one, x, y)), eight(at(&other, x, y)));
            assert!(near(one, other, 1), "{look:?} at {x}, {y}: {one:?}, {other:?}");
        }
    }
}

/// Spokes in a wheel five metres away, a post before it, and what is around it.
#[test]
fn wheels_turn_and_what_is_before_and_around_them_stands_still() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [256u32, 256];
    let post = |x: u32| (150..162).contains(&x);
    let spoke = |x: u32, y: u32| {
        let angle = (y as f32 - 127.5).atan2(x as f32 - 127.5) + std::f32::consts::PI;
        if (angle / std::f32::consts::TAU * 10.0) as u32 % 2 == 0 { 0xff20_2020 } else { 0xffe0_e0e0 }
    };
    let under = texture(&gpu, size, PLAIN, |x, y| if post(x) { 0xff00_00ff } else { spoke(x, y) });
    // The projection of `looks_ahead`: near 0.1, far 1000, half the height is half the distance.
    let depth = |away: f32| (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).to_bits();
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
        let far = (x as f32 - 127.5).hypot(y as f32 - 127.5);
        depth(if post(x) { 3.0 } else if far < 84.4 { 4.55 } else { 20.0 })
    });
    let view = turning::tests::looks_ahead([0.0; 3], 1.0);
    let wheel = wheels::Wheel { middle: [0.0, 5.0, 0.0], reach: 1.5, axle: [0.0, 1.0, 0.0], wide: 0.9, up: [0.0, 0.0, 1.0] };
    let turning = turning::tests::of(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &[wheel]);
    let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
    let still = draw(0.0, &under, Look { fade: 0.001, ..ALL_OF_IT });
    let shot = draw(0.0, &under, Look { spin: 1.75, ..ALL_OF_IT });
    let (mut in_wheel, mut around) = (Vec::new(), 0);
    for y in 0..256u32 {
        for x in 0..256u32 {
            let far = (x as f32 - 127.5).hypot(y as f32 - 127.5);
            let (is, was) = (eight(at(&shot, x, y)), eight(at(&still, x, y)));
            if post(x) {
                assert!(near(is, was, 2), "the post at {x}, {y}: {is:?}, {was:?}");
            } else if far > 88.0 {
                around += 1;
                assert!(near(is, was, 2), "around it at {x}, {y}: {is:?}, {was:?}");
            } else if (20.0..70.0).contains(&far) {
                assert!(grey(is, 3), "nothing of the post at {x}, {y}: {is:?}");
                in_wheel.push((x, y, is[1]));
            }
        }
    }
    assert!(around > 10_000 && in_wheel.len() > 8_000);
    // Half dark and half light, as light adds up.
    // (But for a few right beside the post, whose whole way is behind it.)
    let others: Vec<_> = in_wheel.iter().filter(|(_, _, is)| !(0x70..0xd0).contains(is)).collect();
    assert!(others.len() < in_wheel.len() / 100 && others.iter().all(|(x, _, _)| (146..168).contains(x)), "{} of {}: {others:?}", others.len(), in_wheel.len());
    // A little: the spokes are still there.
    let little = draw(0.0, &under, Look { spin: 0.1, ..ALL_OF_IT });
    let ring: Vec<i32> = (0..360).map(|d| (d as f32).to_radians().sin_cos()).map(|(s, c)| ((127.5 + 50.0 * c) as u32, (127.5 + 50.0 * s) as u32)).filter(|&(x, _)| !post(x)).map(|(x, y)| eight(at(&little, x, y))[1]).collect();
    assert!(ring.iter().max().unwrap() - ring.iter().min().unwrap() > 150);
}

/// An off-road tyre wider than its wheel, with a wing before its upper part, on a road: all of the tyre turns, its blocks too, and nothing else.
#[test]
fn a_wide_tyre_turns_with_its_blocks_and_the_wing_and_the_road_stand_still() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [256u32, 256];
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Is { Rim, Wall(bool), Block, Gap, Wing, Road, Around }
    // In reaches of the wheel, as its wall is seen: how far out and how far down.
    let place = |x: u32, y: u32| {
        let (x, y) = ((x as f32 - 127.5) / 93.0, (y as f32 - 127.5) / 93.0);
        (x.hypot(y), y, ((y.atan2(x) + std::f32::consts::PI) / std::f32::consts::TAU * 36.0) as u32 % 2 == 0)
    };
    let is = |x: u32, y: u32| match place(x, y) {
        (_, down, _) if down > 0.97 => Is::Road,
        (out, down, _) if down < -0.5 && out > 0.75 => Is::Wing,
        (out, ..) if out < 0.55 => Is::Rim,
        (out, _, stripe) if out < 0.93 => Is::Wall(stripe),
        (out, _, true) if out < 1.05 => Is::Block,
        (out, ..) if out < 1.05 => Is::Gap,
        _ => Is::Around,
    };
    let under = texture(&gpu, size, PLAIN, |x, y| match is(x, y) {
        Is::Rim => 0xff80_8080,
        Is::Wall(true) | Is::Block => 0xff20_2020,
        Is::Wall(false) | Is::Gap | Is::Around => 0xffe0_e0e0,
        Is::Wing => 0xff00_00ff,
        Is::Road => 0xff00_ff00,
    });
    let depth = |away: f32| (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).to_bits();
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
        // (The wheel's middle is five metres away. Its wall is farther out than half its width.)
        depth(match is(x, y) { Is::Rim => 4.475, Is::Wall(_) => 4.13, Is::Block => 4.10, Is::Wing => 3.95, Is::Road => 4.2, Is::Gap | Is::Around => 12.0 })
    });
    let view = turning::tests::looks_ahead([0.0; 3], 1.0);
    let wheel = wheels::Wheel { middle: [0.0, 5.0, 0.0], reach: 1.5, axle: [0.0, 1.0, 0.0], wide: 1.5, up: [0.0, 0.0, 1.0] };
    let turning = turning::tests::of(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &[wheel]);
    let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
    let still = draw(0.0, &under, Look { fade: 0.001, ..ALL_OF_IT });
    let shot = draw(0.0, &under, Look { spin: 1.75, ..ALL_OF_IT });
    let mut seen = [0; 4];
    let mut blocks = [Vec::new(), Vec::new()];
    for y in 0..256u32 {
        for x in 0..256u32 {
            let (now, was, (out, down, _)) = (eight(at(&shot, x, y)), eight(at(&still, x, y)), place(x, y));
            match is(x, y) {
                what @ (Is::Wing | Is::Road) => {
                    seen[(what == Is::Road) as usize] += 1;
                    assert!(near(now, was, 2), "{what:?} at {x}, {y}: {now:?}, {was:?}");
                }
                Is::Around if out > 1.12 => {
                    seen[2] += 1;
                    assert!(near(now, was, 2), "around it at {x}, {y}: {now:?}, {was:?}");
                }
                // (All the way of what is right below the wing is behind it.)
                Is::Wall(_) if (0.62..0.9).contains(&out) && down < 0.85 && !(down < -0.45 && out > 0.73) => {
                    seen[3] += 1;
                    assert!(grey(now, 3) && (0x70..0xd0).contains(&now[1]), "the tyre's wall at {x}, {y}: {now:?}");
                }
                // (Right beside the wing much of the way is behind it.)
                Is::Block | Is::Gap if (0.97..1.02).contains(&out) && (-0.3..0.7).contains(&down) => {
                    blocks[0].push(was[1]);
                    blocks[1].push(now[1]);
                    assert!(grey(now, 3), "nothing of the wing at {x}, {y}: {now:?}");
                }
                _ => {}
            }
        }
    }
    assert!(seen.iter().all(|&n| n > 2000), "{seen:?}");
    let [before, after] = blocks.map(|b| (b.len(), b.iter().max().unwrap() - b.iter().min().unwrap()));
    assert!(before.0 > 500 && before.1 > 150 && after.1 < 50, "{before:?}, {after:?}");
}

#[test]
fn the_depth_of_a_frame_is_taken_over_whatever_its_format() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [256u32, 256];
    let under = texture(&gpu, size, PLAIN, |x, _| if x / 8 % 2 == 0 { 0xff20_2020 } else { 0xffe0_e0e0 });
    let view = turning::tests::looks_ahead([0.0; 3], 1.0);
    let wheel = wheels::Wheel { middle: [0.0, 5.0, 0.0], reach: 1.5, axle: [0.0, 1.0, 0.0], wide: 0.9, up: [0.0, 0.0, 1.0] };
    for (i, format) in [40u32, 20, 39, 19].into_iter().enumerate() {
        // (Cleared to nought, everything is at the far end: no wheel. Then all of it is where the wheel is.)
        for (away, turns) in [(1000.0f32, false), (4.55, true)] {
            let depth = turning::tests::cleared(&gpu, size, DXGI_FORMAT(format as i32), 0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9);
            let frame = larp_gpu::studio::Depth { texture: depth, size, to_world: view[0], to_clip: view[1], jitter: [0.0; 2], hold: Box::new(()) };
            let mut kept = None;
            let turning = Turning::of(&gpu.device, &frame, &wheels::Car { wheels: vec![wheel], ..Default::default() }, 0.0, false, &mut kept).unwrap().unwrap();
            assert!(kept.is_some());
            // SAFETY: both live until it has run.
            gpu.run(|list| unsafe { turning.take(list, &frame.texture) });
            let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
            let shot = draw(0.0, &under, Look { spin: 1.75, ..ALL_OF_IT });
            let across = (eight(at(&shot, 100, 100))[1] - eight(at(&shot, 108, 100))[1]).abs();
            assert_eq!(across < 100, turns, "{i}, format {format}, {away} metres: {across}");
        }
    }
}

#[test]
fn on_a_bright_screen_the_photo_studio_s_settings_keep_what_is_brighter_than_white() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    // (About 100, 300 and 1000 nits, white being 200.)
    let mut draw = draw_with(&gpu, DXGI_FORMAT_R10G10B10A2_UNORM, TALL, None);
    for word in [520u32, 636, 769] {
        let tex = texture(&gpu, TALL, DXGI_FORMAT_R10G10B10A2_UNORM, |_, _| 3 << 30 | word | word << 10 | word << 20);
        for look in [Look { mood: 7, ..ALL_OF_IT }, Look { blur: 2, clarity: 1.0, ..ALL_OF_IT }] {
            let c = ten(at(&draw(200.0, &tex, look), 1, 1));
            assert!(grey(c, 2), "{look:?}: {c:?}");
            // (Black and white has contrast of its own, below white.)
            let by = if look.mood == 7 && word < 600 { 40 } else { 4 };
            assert!((c[0] - word as i32).abs() <= by, "{word}, {look:?}: {c:?}");
        }
    }
}

/// A street: a wall far behind it, a car that goes to the right, below it the road, and a post that stands nearer than the car.
#[test]
fn the_world_goes_past_the_car_and_the_car_stays_as_it_is() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [640u32, 360];
    let [right, up] = [|x: u32| (x as f32 + 0.5 - 320.0) / 360.0, |y: u32| (180.0 - y as f32 - 0.5) / 360.0];
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Is { Car, Post, Road, Below, Wall, Sky }
    // The camera is a metre above the road. The car's side is five metres away, the post three, the wall twenty.
    let is = |x: u32, y: u32| {
        let (r, u) = (right(x), up(y));
        match () {
            _ if (3.0 * r - 0.6).abs() < 0.06 && 3.0 * u < 0.2 && 3.0 * u > -1.0 => (Is::Post, 3.0),
            _ if (5.0 * r).abs() < 2.0 && 5.0 * u < 0.2 && 5.0 * u > -0.8 => (Is::Car, 5.0),
            _ if u < 0.0 && -1.0 / u < 20.0 => {
                let away = -1.0 / u;
                (if (away * r).abs() < 2.0 && (5.0..6.8).contains(&away) { Is::Below } else { Is::Road }, away)
            }
            _ if 20.0 * u < 6.0 => (Is::Wall, 20.0),
            _ => (Is::Sky, 5000.0),
        }
    };
    let along = |x: u32, y: u32, wide: f32| (is(x, y).1 * right(x) / wide).floor() as i32 % 2 == 0;
    let under = texture(&gpu, size, PLAIN, |x, y| match is(x, y).0 {
        Is::Car => if x / 2 % 2 == 0 { 0xff00_00ff } else { 0xff00_00a0 },
        Is::Post => 0xff00_ff00,
        // (Stripes as wide as the world goes past in the time.)
        Is::Road => if along(x, y, 0.25) { 0xff20_2020 } else { 0xffc0_c0c0 },
        Is::Below => 0xff10_1010,
        Is::Wall => if along(x, y, 0.25) { 0xff20_2020 } else { 0xffc0_c0c0 },
        Is::Sky => 0xffff_8080,
    });
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| (0.1 * 1000.0 / 999.9 / is(x, y).1 - 0.1 / 999.9).max(0.0).to_bits());
    let view = turning::tests::looks_ahead([0.0; 3], 640.0 / 360.0);
    let body = wheels::Body { middle: [0.0, 5.9, -0.3], to_side: [0.0, -0.9, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = |x: f32, y: f32| wheels::Wheel { middle: [x, y, -0.7], reach: 0.3, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    let wheels = vec![wheel(1.2, 5.3), wheel(-1.2, 5.3)];
    let car = wheels::Car { wheels, goes: [25.0, 0.0, 0.0], body: Some(body) };
    let show = |car: &wheels::Car, look: Look| {
        let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, car, 0.02);
        draw_with(&gpu, PLAIN, size, Some(turning))(0.0, &under, look)
    };
    let shot = show(&car, Look { rush: 0.02, ..ALL_OF_IT });
    // A car that stands: nothing goes past, and nothing is made for it.
    let still = show(&wheels::Car { goes: [0.0; 3], ..car.clone() }, Look { rush: 0.02, ..ALL_OF_IT });
    let is_wheel = |r: f32, u: f32| (r.abs() - 1.2).hypot(u + 0.7) < 0.36;
    let plain = show(&wheels::Car::default(), Look { fade: 0.001, ..ALL_OF_IT });
    assert!((0..360).all(|y| (0..640).all(|x| near(eight(at(&still, x, y)), eight(at(&plain, x, y)), 1))));
    let mut seen = [0; 6];
    for y in 0..360u32 {
        for x in 0..640u32 {
            let (what, now) = (is(x, y).0, eight(at(&shot, x, y)));
            let was = eight(at(&still, x, y));
            // How far from its middle the post is seen at some time: half a metre goes past in all, three metres away.
            let by_post = (3.0 * right(x) - 0.6).abs() < 0.06 + 0.26 && 3.0 * up(y) < 0.22 && 3.0 * up(y) > -1.02;
            match what {
                Is::Car if !by_post && !is_wheel(right(x) * 5.0, up(y) * 5.0) => {
                    seen[0] += 1;
                    // (Its last texel can have a little of what is beside it.)
                    let within = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].iter().all(|&(x, y)| is(x, y).0 == Is::Car);
                    assert!(near(now, was, if within { 2 } else { 24 }), "the car at {x}, {y}: {now:?}, {was:?}");
                }
                // The post is a quarter of the time where it was, and the car is behind it.
                Is::Post if 3.0 * up(y) < 0.0 && 3.0 * up(y) > -0.4 => {
                    seen[1] += 1;
                    assert!(now[0] > 0x80 && now[1] > 0x40 && now[1] < 0xc0 && now[2] < 0x20, "the car behind the post at {x}, {y}: {now:?}");
                }
                Is::Car if by_post && (3.0 * right(x) - 0.6).abs() < 0.2 && (3.0 * up(y)).abs() < 0.08 => {
                    seen[2] += 1;
                    assert!(now[1] > 0x40, "the post goes past the car at {x}, {y}: {now:?}");
                }
                // (The stripes are gone where as many dark as light ones went by; not where the car or the picture's edge is near.)
                Is::Road if (0..360).contains(&y) && y > 300 && (40..600).contains(&x) && !by_post => {
                    seen[3] += 1;
                    assert!(grey(now, 3) && (0x60..0xb0).contains(&now[1]), "the road at {x}, {y}: {now:?}");
                }
                Is::Wall if (60..150).contains(&y) && (40..600).contains(&x) => {
                    seen[4] += 1;
                    assert!(grey(now, 3) && (0x50..0xb8).contains(&now[1]), "the wall at {x}, {y}: {now:?}");
                }
                Is::Sky if y < 40 => {
                    seen[5] += 1;
                    assert!(near(now, was, 2), "the sky at {x}, {y}: {now:?}, {was:?}");
                }
                _ => {}
            }
        }
    }
    assert!(seen.iter().all(|&n| n > 100), "{seen:?}");
    let road = |shot: &Shot| (100..500).map(|x| eight(at(shot, x, 340))[1]).fold([255, 0], |[least, most], n| [least.min(n), most.max(n)]);
    assert!(road(&still)[0] <= 0x22 && road(&still)[1] >= 0xbe, "{:?}", road(&still));
    // With what looks around, and on a tape: the smaller pictures are made of it as it goes past.
    for look in [Look { halo: 1.0, clarity: 0.5, ..ALL_OF_IT }, Look { tape: 0.3, ..ALL_OF_IT }] {
        let [least, most] = road(&show(&car, Look { rush: 0.02, ..look }));
        assert!(most - least < 0x50, "{look:?}: {least}, {most}");
    }
}

/// A post before a still sky, softer in the picture than in the depth, and a stud of the road beside the car's door.
#[test]
fn what_the_car_mirrors_goes_past_and_its_paint_stays() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [640u32, 360];
    let [right, up] = [|x: u32| (x as f32 + 0.5 - 320.0) / 360.0, |y: u32| (180.0 - y as f32 - 0.5) / 360.0];
    // The car's flat side five metres away, and the road; a line it mirrors from fifteen metres away, and one that is painted on it. And a place that
    // the sun shines on, where the paint mirrors much less than that is brighter.
    let is_car = |x: u32, y: u32| (5.0 * right(x)).abs() < 2.0 && 5.0 * up(y) < 0.2 && 5.0 * up(y) > -0.8;
    let away = |x: u32, y: u32| if is_car(x, y) { 5.0 } else if up(y) < -0.05 { -1.0 / up(y) } else { 20.0 };
    let (mirrored, painted, sunny) = (249..252, 319..322, 285..296);
    let under = texture(&gpu, size, PLAIN, |x, y| match () {
        _ if !is_car(x, y) => 0xff40_4040,
        _ if mirrored.contains(&x) || painted.contains(&x) => 0xffff_ffff,
        _ if sunny.contains(&x) => 0xff7a_7aff,
        _ => 0xff5a_5ac0,
    });
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| (0.1 * 1000.0 / 999.9 / away(x, y) - 0.1 / 999.9f32).max(0.0).to_bits());
    let view = turning::tests::looks_ahead([0.0; 3], 640.0 / 360.0);
    let body = wheels::Body { middle: [0.0, 5.9, -0.3], to_side: [0.0, -0.9, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = |x: f32, y: f32| wheels::Wheel { middle: [x, y, -0.7], reach: 0.3, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    let car = wheels::Car { wheels: vec![wheel(1.2, 5.3), wheel(-1.2, 5.3)], goes: [25.0, 0.0, 0.0], body: Some(body) };
    let half = |v: [u16; 4]| v.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<u8>>();
    let wide = |of: &dyn Fn(u32) -> [u16; 4]| wide_texels(&gpu, size, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, |x, _| half(of(x)));
    // `rough`: how rough it is, as half a number.
    let show = |rough: Option<u16>| {
        let mirrors = rough.map(|rough| Mirrors {
            size,
            faces: wide(&|_| [0, 0xbc00, 0, rough]),
            shine: wide(&|x| if (270..310).contains(&x) { [0x291f; 4] } else { [0x3800; 4] }),
            paint: wide(&|x| if painted.contains(&x) { [0x3c00; 4] } else { [0x3800, 0x2e66, 0x2e66, 0x3c00] }),
            far: wide_texels(&gpu, size, DXGI_FORMAT_R16_FLOAT, 2, |_, _| 0x4b80u16.to_le_bytes().to_vec()),
            glass: None,
        });
        let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &car, 0.02);
        draw_mirrors(&gpu, PLAIN, size, Some(turning), mirrors)(0.0, &under, Look { rush: 0.02, ..ALL_OF_IT })
    };
    let (known, unknown, rough) = (show(Some(0x2e66)), show(None), show(Some(0x3c00)));
    // Green: only the lines have it.
    let line = |shot: &Shot, x: u32| eight(at(shot, x, 180))[1];
    for x in 200..350 {
        let was = line(&unknown, x);
        assert_eq!(was > 200, mirrored.contains(&x) || painted.contains(&x), "without what it mirrors, at {x}: {was}");
        // (What does not shine mirrors nothing.)
        assert!((line(&rough, x) - was).abs() < 3, "rough, at {x}");
        let now = line(&known, x);
        // It is twenty metres away in the mirror, and half a metre goes past: four and a half texels to each side.
        match x {
            247..=253 => assert!((60..190).contains(&now), "the line that is mirrored, at {x}: {now}"),
            243..=257 => {}
            _ => assert!((now - was).abs() < 12, "beside it, or painted, at {x}: {now}, {was}"),
        }
    }
}

/// A car before a light wall, on a road: only the car becomes brighter or darker, whether it stands or goes, and there is no line around it.
#[test]
fn the_player_s_light_is_the_car_s_alone() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    // (The depth is smaller than the picture, as an upscaler has it, and the picture's edges are soft.)
    let (size, small) = ([1280u32, 720], [800u32, 450]);
    let place = |x: f32, y: f32, of: [u32; 2]| [(x - of[0] as f32 / 2.0) / of[1] as f32, (of[1] as f32 / 2.0 - y) / of[1] as f32];
    let is_car = |[r, u]: [f32; 2]| (5.0 * r).abs() < 2.0 && 5.0 * u < 0.2 + 0.1 * r && 5.0 * u > -0.8;
    let is_wheel = |[r, u]: [f32; 2]| ((5.0 * r).abs() - 1.2).hypot(5.0 * u + 0.7) < 0.36;
    // How much of each texel is the car; and whether that is the same for all that are up to four beside it.
    let covered: Vec<f32> = (0..720 * 1280u32).map(|i| {
        let part = |i: u32| (i as f32 + 0.5) / 4.0 * 2.0 - 0.5;
        (0..16).filter(|n| is_car(place((i % 1280) as f32 + part(n % 4), (i / 1280) as f32 + part(n / 4), size))).count() as f32 / 16.0
    }).collect();
    let covers = |x: u32, y: u32| covered[(y * 1280 + x) as usize];
    let even: Vec<bool> = (0..720 * 1280i32).map(|i| {
        let near = |a: i32, b: i32| covers((i % 1280 + a).clamp(0, 1279) as u32, (i / 1280 + b).clamp(0, 719) as u32);
        (-4..=4).all(|n| near(n, 0) == near(0, 0) && near(0, n) == near(0, 0))
    }).collect();
    let to_light = |c: f32| if c < 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let deep = texture(&gpu, small, DXGI_FORMAT_R32_FLOAT, |x, y| {
        let at = place(x as f32 + 0.5, y as f32 + 0.5, small);
        let away = if is_car(at) { 5.0 } else if at[1] < -0.05 { -1.0 / at[1] } else { 20.0 };
        (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9f32).max(0.0).to_bits()
    });
    let view = turning::tests::looks_ahead([0.0; 3], 1280.0 / 720.0);
    let body = wheels::Body { middle: [0.0, 5.9, -0.3], to_side: [0.0, -0.9, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = |x: f32| wheels::Wheel { middle: [x, 5.3, -0.7], reach: 0.3, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    // On a plain screen, and on one in HDR, white being 200 nits.
    for (white, goes) in [(0.0, 0.0), (0.0, 25.0), (200.0f32, 0.0), (200.0, 25.0)] {
        let (format, one) = if white > 0.0 { (DXGI_FORMAT_R10G10B10A2_UNORM, 4.0) } else { (PLAIN, 1.0) };
        let to_screen = |l: f32| match l {
            _ if white > 0.0 => {
                let p = (l * white / 10_000.0).powf(0.159_301_76);
                ((0.835_937_5 + 18.851_563 * p) / (1.0 + 18.6875 * p)).powf(78.84375) * 1023.0
            }
            _ if l < 0.003_130_8 => l * 12.92 * 255.0,
            _ => (1.055 * l.powf(1.0 / 2.4) - 0.055) * 255.0,
        };
        // (A dark car with a wall that is nearly white behind it, or three times as bright as that in HDR, and the road.)
        let (paint, road) = (to_light(70.0 / 255.0), to_light(90.0 / 255.0));
        let wall = to_light(230.0 / 255.0) * if white > 0.0 { 3.0 } else { 1.0 };
        let behind = |y: u32| if place(0.0, y as f32 + 0.5, size)[1] < -0.05 { road } else { wall };
        let shows = |car: f32, x: u32, y: u32| to_screen(covers(x, y) * car + (1.0 - covers(x, y)) * behind(y));
        let word = |c: u32| if white > 0.0 { 3 << 30 | c | c << 10 | c << 20 } else { 0xff00_0000 | c * 0x01_0101 };
        let read = |s: &Shot, x: u32, y: u32| if white > 0.0 { ten(at(s, x, y))[1] } else { eight(at(s, x, y))[1] };
        let under = texture(&gpu, size, format, |x, y| word(shows(paint, x, y).round() as u32));
        let car = wheels::Car { wheels: vec![wheel(1.2), wheel(-1.2)], goes: [goes, 0.0, 0.0], body: Some(body) };
        let show = |light: f32| {
            let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, small, &view, &car, 0.02);
            draw_with(&gpu, format, size, Some(turning))(white, &under, Look { rush: 0.02, light, ..ALL_OF_IT })
        };
        let plain = show(0.0);
        for light in [-2.0f32, 1.0, 2.0] {
            let shot = show(light);
            // Twice as bright, or half, for each of them; what is brighter comes less near to white.
            let by = light.exp2();
            let is = if by > 1.0 { paint * by / (1.0 + (by - 1.0) * paint / one) } else { paint * by };
            let (mut seen, mut off, mut edges) = ([0; 2], 0.0, 0);
            for (y, x) in (0..720).flat_map(|y| (0..1280).map(move |x| (y, x))) {
                let (much, now, was) = (covers(x, y), read(&shot, x, y), read(&plain, x, y));
                if is_wheel(place(x as f32, y as f32, size)) {
                    continue;
                }
                let far = even[(y * 1280 + x) as usize];
                if much == 1.0 && far {
                    seen[0] += 1;
                    assert!((now as f32 - to_screen(is)).abs() < 3.0 * one, "the car at {x}, {y} with {light}, {white}: {now}, {was}");
                } else if much == 0.0 && far {
                    seen[1] += 1;
                    assert!((now - was).abs() <= 1, "beside it at {x}, {y} with {light}, {white}: {now}, {was}");
                } else if goes == 0.0 {
                    // Its edge is as soft as it was, between the two.
                    edges += 1;
                    let between = [to_screen(is), to_screen(behind(y))];
                    let (least, most) = (between[0].min(between[1]), between[0].max(between[1]));
                    assert!(now as f32 > least - 12.0 * one && (now as f32) < most + 12.0 * one, "its edge at {x}, {y} with {light}, {white}: {now}, {was}");
                    off += (now as f32 - shows(is, x, y)).abs();
                }
            }
            assert!(seen.iter().all(|&n| n > 10_000), "{seen:?}");
            assert!(goes > 0.0 || edges > 1000 && off / (edges as f32) < 6.0 * one, "its edges with {light}, {white}: {} for {edges}", off / edges as f32);
        }
    }
}

/// A dark post that ends a little before the picture does, before a light sky: what was behind it is as light on the one side as on the other.
#[test]
fn what_ends_beside_the_picture_s_edge_goes_past_like_the_rest() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [640u32, 360];
    // (The same post in the middle, and beside the edge.)
    let post = |x: u32| (300..400).contains(&x) || (530..630).contains(&x);
    let car = |x: u32, y: u32| (20..60).contains(&x) && (200..240).contains(&y);
    let under = texture(&gpu, size, PLAIN, |x, y| if car(x, y) { 0xff00_00ff } else if post(x) && y < 180 { 0xff20_2020 } else if y < 180 { 0xffe0_e0e0 } else { 0xff40_4040 });
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
        let up = (180.0 - y as f32 - 0.5) / 360.0;
        let away = if car(x, y) { 5.0 } else if post(x) && y < 180 { 6.0 } else if y < 180 { 990.0 } else { (-1.0 / up).min(990.0) };
        (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9f32).max(0.0).to_bits()
    });
    let view = turning::tests::looks_ahead([0.0; 3], 640.0 / 360.0);
    let body = wheels::Body { middle: [-3.9, 5.2, -0.5], to_side: [0.0, -0.4, 0.0], to_front: [0.5, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = wheels::Wheel { middle: [-3.9, 5.3, -0.7], reach: 0.1, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    let car = wheels::Car { wheels: vec![wheel], goes: [40.0, 0.0, 0.0], body: Some(body) };
    let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &car, 0.025);
    let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
    let shot = (0..16).map(|_| draw(0.0, &under, Look { rush: 0.025, ..ALL_OF_IT })).last().unwrap();
    // It goes 60 texels past in all: 30 beside its edge there is none of it, and at its edge half.
    for y in [40, 90, 140] {
        let row = |first: u32| (first..first + 108).map(|x| eight(at(&shot, x, y))[1]).collect::<Vec<i32>>();
        let (middle, beside) = (row(300), row(530));
        assert!(middle[50] < 0x30 && middle[99] > 0x80, "{y}: {middle:?}");
        for (x, (a, b)) in middle.iter().zip(&beside).enumerate() {
            assert!((a - b).abs() < 9, "{x}, {y}: {a}, {b}");
        }
    }
}

/// A light post that goes past before a dark wheel that turns: from the one to the other it only gets darker, and where the wheel stands it stays
/// as round as without the post.
#[test]
fn a_post_goes_past_before_a_wheel_that_turns() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    // (As in a game: far beside the middle, and of a depth smaller than the picture.)
    let (size, small) = ([704u32, 256], [440u32, 160]);
    let middle = 352.0 + 4.0 / 4.25 * 256.0;
    // The wheel's wall is 4.25 metres away; and the road, in which it stands a little, 1.46 below the eye.
    let away = |x: f32, y: f32, post: bool| {
        let (out, road) = ((x - middle).hypot(y - 128.0) * 4.25 / 256.0, 1.46 * 256.0 / (y - 128.0).max(0.001));
        if post && (x - middle).abs() < 8.3 { 2.5 } else { (if out < 1.5 { 4.25 } else { 6.0f32 }).min(road) }
    };
    let light = |x: u32, y: u32, post: bool| {
        // (Its edges are of both.)
        let sum: u32 = (0..16).map(|k| match away(x as f32 + (k % 4) as f32 / 4.0 + 0.125, y as f32 + (k / 4) as f32 / 4.0 + 0.125, post) { 2.5 => 0xe0, 4.25 => 0x30, 6.0 => 0x40, _ => 0x80 }).sum();
        0xff00_0000 | 0x01_0101 * (sum / 16)
    };
    let view = turning::tests::looks_ahead([0.0; 3], 2.75);
    let wheel = wheels::Wheel { middle: [4.0, 5.0, 0.0], reach: 1.5, axle: [0.0, 1.0, 0.0], wide: 1.5, up: [0.0, 0.0, 1.0] };
    let body = wheels::Body { middle: [0.0, 6.6, 1.0], to_side: [0.0, -0.8, 0.0], to_front: [9.0, 0.0, 0.0], to_roof: [0.0, 0.0, 3.0] };
    let car = wheels::Car { wheels: vec![wheel], goes: [4.0, 0.0, 0.0], body: Some(body) };
    let shot = |post: bool| {
        let under = texture(&gpu, size, PLAIN, |x, y| light(x, y, post));
        let mut draw = draw_each(&gpu, PLAIN, size);
        // (The depth of each picture is off its place by something else, as an upscaler wants it.)
        (0..16u32).map(|n| {
            let jitter = [(n * 5 % 16) as f32 / 16.0 - 0.5, (n * 7 % 16) as f32 / 16.0 - 0.5];
            let deep = texture(&gpu, small, DXGI_FORMAT_R32_FLOAT, |x, y| {
                (0.1 * 1000.0 / 999.9 / away(1.6 * (x as f32 + 0.5 - jitter[0]), 1.6 * (y as f32 + 0.5 - jitter[1]), post) - 0.1 / 999.9f32).to_bits()
            });
            let turning = Turning { jitter, ..turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, small, &view, &car, 0.025) };
            draw(0.0, &under, Look { rush: 0.025, spin: 1.75, ..ALL_OF_IT }, Some(&turning), None)
        }).last().unwrap()
    };
    let (with, without) = (shot(true), shot(false));
    let green = |shot: &Shot, x: u32, y: u32| i32::from(eight(at(shot, x, y))[1]);
    let first = middle as u32 - 28;
    for y in (60..200).step_by(5) {
        let row: Vec<i32> = (first..first + 56).map(|x| green(&with, x, y)).collect();
        assert!(row[0] < 0x40 && row[28] > 0xd0 && row[55] < 0x40, "{y}: {row:?}");
        let back = row[..29].windows(2).map(|w| w[0] - w[1]).chain(row[28..].windows(2).map(|w| w[1] - w[0])).max().unwrap();
        assert!(back < 6, "{y}: {back}: {row:?}");
    }
    let dark = |shot: &Shot, x: u32| (180..256).filter(|&y| green(shot, x, y) < 0x50).count();
    // (The road's line is 36 lines down from there.)
    assert!((first + 8..first + 14).all(|x| dark(&without, x) > 36), "{:?}", (first..first + 56).map(|x| dark(&without, x)).collect::<Vec<_>>());
    for x in (first - 30..first + 12).chain(first + 44..first + 86) {
        assert!(dark(&with, x).abs_diff(dark(&without, x)) < 2, "{x}: {}, {}", dark(&with, x), dark(&without, x));
    }
}

/// A fence of which each hole is as wide as some texels of the depth, before a light and a dark half: no hole stays as it was.
#[test]
fn a_fence_goes_past_as_one() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [640u32, 360];
    for wide in [6, 8, 10, 12] {
        let mut worst = 0;
        let wire = |x: u32, y: u32| (x + y) % wide == 0 || (x + 1000 - y) % wide == 0;
        let bush = |x: u32| x % 160 < 80;
        let under = texture(&gpu, size, PLAIN, |x, y| if y >= 180 { 0xff40_4040 } else if wire(x, y) { 0xff60_6060 } else if bush(x) { 0xff20_2020 } else { 0xffe0_e0e0 });
        let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
            let up = (180.0 - y as f32 - 0.5) / 360.0;
            let away = if y >= 180 { (-1.0 / up).min(990.0) } else if wire(x, y) { 6.0 } else if bush(x) { 20.0 } else { 990.0 };
            (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9f32).max(0.0).to_bits()
        });
        let view = turning::tests::looks_ahead([0.0; 3], 640.0 / 360.0);
        let body = wheels::Body { middle: [-3.9, 5.2, -9.5], to_side: [0.0, -0.4, 0.0], to_front: [0.5, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
        let wheel = wheels::Wheel { middle: [-3.9, 5.3, -9.7], reach: 0.1, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
        let car = wheels::Car { wheels: vec![wheel], goes: [40.0, 0.0, 0.0], body: Some(body) };
        let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &car, 0.025);
        let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
        let shot = (0..16).map(|_| draw(0.0, &under, Look { rush: 0.025, ..ALL_OF_IT })).last().unwrap();
        // Up and down it is as even as the wires let it be: a hole that stayed would be lighter or darker than those above and below it.
        for x in (100..540).step_by(7) {
            let column: Vec<i32> = (40..140).map(|y| eight(at(&shot, x, y))[1]).collect();
            let (least, most) = (column.iter().min().unwrap(), column.iter().max().unwrap());
            worst = worst.max(most - least);
        }
        assert!(worst < 34, "{wide}: {worst}");
    }
}

#[test]
fn nothing_that_goes_past_leaves_its_edge_behind() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [640u32, 360];
    let [right, up] = [|x: u32| (x as f32 + 0.5 - 320.0) / 360.0, |y: u32| (180.0 - y as f32 - 0.5) / 360.0];
    let car = |x: u32, y: u32| (5.0 * right(x)).abs() < 2.0 && (-0.8..0.0).contains(&(5.0 * up(y)));
    let stud = |x: u32, y: u32| (4.9 * right(x)).abs() < 0.05 && (-1.0..-0.95).contains(&(4.9 * up(y)));
    let post = |x: u32, by: u32| x >= 100 - by && x < 112 + by;
    let under = texture(&gpu, size, PLAIN, |x, y| match () {
        _ if car(x, y) => 0xff00_00ff,
        _ if stud(x, y) => 0xffff_ffff,
        // (One texel more than in the depth.)
        _ if y < 180 && post(x, 1) => 0xff00_0000,
        _ if y < 180 => 0xffe0_c0a0,
        _ => 0xff40_4040,
    });
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
        let away = match () {
            _ if car(x, y) => 5.0,
            _ if stud(x, y) => 4.9,
            _ if y < 180 && post(x, 0) => 12.0,
            _ if y < 180 => 990.0,
            _ => (-1.0 / up(y)).min(990.0),
        };
        (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).max(0.0).to_bits()
    });
    let view = turning::tests::looks_ahead([0.0; 3], 640.0 / 360.0);
    let body = wheels::Body { middle: [0.0, 5.9, -0.3], to_side: [0.0, -0.9, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = |x: f32, y: f32| wheels::Wheel { middle: [x, y, -0.7], reach: 0.3, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    let car = wheels::Car { wheels: vec![wheel(1.6, 5.3), wheel(-1.6, 5.3)], goes: [40.0, 0.0, 0.0], body: Some(body) };
    let turning = turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &car, 0.025);
    let mut draw = draw_with(&gpu, PLAIN, size, Some(turning));
    let first = draw(0.0, &under, Look { rush: 0.025, ..ALL_OF_IT });
    // With all of its parts; and the first one alone is not far from that.
    let shot = (1..16).map(|_| draw(0.0, &under, Look { rush: 0.025, ..ALL_OF_IT })).last().unwrap();
    let light = |x: u32, y: u32| i32::from(eight(at(&shot, x, y))[1]);
    for y in [30, 80, 130] {
        // It goes 30 texels past, evenly: no line is darker than both beside it.
        let row: Vec<i32> = (70..142).map(|x| light(x, y)).collect();
        assert!(row.windows(5).all(|w| w[2] > w[0].min(w[4]) - 5), "{y}: {row:?}");
        assert!(light(60, y) > 0xb8 && light(106, y) < 0xb0, "{y}: {row:?}");
        for x in 70..142 {
            assert!((i32::from(eight(at(&first, x, y))[1]) - light(x, y)).abs() < 24, "the first part at {x}, {y}: {:?}, {row:?}", eight(at(&first, x, y)));
        }
    }
    // The stud is a line as long as the way is, hardly lighter than the road.
    let rows: Vec<u32> = (0..360).filter(|&y| stud(320, y)).collect();
    assert!(rows.len() > 2);
    for &y in &rows[1..rows.len() - 1] {
        assert!((0x38..0x70).contains(&light(320, y)), "{y}: {}", light(320, y));
    }
}

/// How long each draw of a picture takes, in milliseconds.
fn each_draw(gpu: &Gpu, draw: impl FnOnce()) -> Vec<f32> {
    let heap = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 32, NodeMask: 0 };
    let mut made: Option<ID3D12QueryHeap> = None;
    // SAFETY: plain creations, and what the card has written once it is through.
    unsafe {
        gpu.device.CreateQueryHeap(&heap, &mut made).unwrap();
        *super::CLOCK.lock().unwrap() = Some((made.unwrap(), 0));
        draw();
        let (heap, many) = super::CLOCK.lock().unwrap().take().unwrap();
        let to = committed(&gpu.device, D3D12_HEAP_TYPE_READBACK, 256);
        gpu.run(|list| list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, many, &to, 0));
        let mut p = std::ptr::null_mut();
        to.Map(0, None, Some(&mut p)).unwrap();
        let all = std::slice::from_raw_parts(p.cast::<u64>(), many as usize).to_vec();
        to.Unmap(0, None);
        let fast = gpu.queue.GetTimestampFrequency().unwrap() as f32;
        all.windows(2).map(|w| ((w[1] - w[0]) as f32 / fast * 10_000.0).round() / 10.0).collect()
    }
}

#[test]
#[ignore = "how long the card takes for a picture of 3840 x 2160 with the world going past, for whoever wants to know"]
fn how_long_the_world_takes_to_go_past() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let (size, small) = ([3840u32, 2160], [2227u32, 1253]);
    let under = texture(&gpu, size, PLAIN, |x, y| 0xff00_0000 | (x * 7919 ^ y * 104_729) & 0x7f_7f7f);
    let deep = texture(&gpu, small, DXGI_FORMAT_R32_FLOAT, |x, y| {
        let u = (626.5 - y as f32) / 1253.0;
        let post = (x / 40).is_multiple_of(9);
        let away: f32 = if post { 4.0 } else if u < -0.05 { -1.0 / u } else { 20.0 };
        (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).to_bits()
    });
    let view = turning::tests::looks_ahead([0.0; 3], 3840.0 / 2160.0);
    let body = wheels::Body { middle: [0.0, 5.9, -0.3], to_side: [0.0, -0.9, 0.0], to_front: [2.0, 0.0, 0.0], to_roof: [0.0, 0.0, 0.5] };
    let wheel = wheels::Wheel { middle: [1.2, 5.3, -0.7], reach: 0.3, axle: [0.0, 1.0, 0.0], wide: 0.1, up: [0.0, 0.0, 1.0] };
    let car = wheels::Car { wheels: vec![wheel], goes: [38.0, 0.0, 0.0], body: Some(body) };
    for taken in [0.0, 0.0125, 0.025, 0.05] {
        let turning = (taken > 0.0).then(|| turning::tests::past_it(&deep.resource, DXGI_FORMAT_R32_FLOAT, small, &view, &car, taken));
        // `LARP_TEST_MIRRORS`: with a car that mirrors all over.
        let half = |v: [u16; 4]| v.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<u8>>();
        let wide = |v: [u16; 4]| wide_texels(&gpu, small, DXGI_FORMAT_R16G16B16A16_FLOAT, 8, |_, _| half(v));
        // (Towards the camera, half a hundredth rough; a third; fifteen metres.)
        let mirrors = std::env::var("LARP_TEST_MIRRORS").ok().map(|_| Mirrors {
            size: small, faces: wide([0, 0xbc00, 0, 0x2e66]), shine: wide([0x3555; 4]), paint: wide([0x3555; 4]),
            far: wide_texels(&gpu, small, DXGI_FORMAT_R16_FLOAT, 2, |_, _| 0x4b80u16.to_le_bytes().to_vec()),
            glass: None,
        });
        let mut draw = draw_mirrors(&gpu, PLAIN, size, turning, mirrors);
        draw(0.0, &under, Look { fade: 0.001, rush: taken, ..ALL_OF_IT });
        let begins = std::time::Instant::now();
        for _ in 0..5 {
            draw(0.0, &under, Look { fade: 0.001, rush: taken, ..ALL_OF_IT });
        }
        println!("{taken} s: {:.1} ms", begins.elapsed().as_secs_f32() * 200.0);
        println!("    {:?}", each_draw(&gpu, || drop(draw(0.0, &under, Look { fade: 0.001, rush: taken, ..ALL_OF_IT }))));
    }
}

/// A half float, and back.
fn half_to(n: u16) -> f32 {
    let (sign, exponent, rest) = (if n >> 15 == 1 { -1.0 } else { 1.0 }, i32::from(n >> 10 & 31), f32::from(n & 1023));
    sign * if exponent == 0 { rest * 2f32.powi(-24) } else { (1.0 + rest / 1024.0) * 2f32.powi(exponent - 15) }
}

fn half_of(n: f32) -> u16 {
    let bits = n.abs().to_bits();
    let sign = if n < 0.0 { 1 << 15 } else { 0 };
    let exponent = (bits >> 23) as i32 - 127 + 15;
    sign | if exponent <= 0 { (n.abs() * 2f32.powi(24)) as u16 } else { (exponent.min(30) as u16) << 10 | (bits >> 13 & 1023) as u16 }
}

#[test]
#[ignore = "wants a picture of 1280 x 720 (red, green, blue, 255) in LARP_TEST_PICTURE, and writes beside it what the photo studio makes of it"]
fn a_picture_as_the_photo_studio_shows_it() {
    let _card_test = one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let path = std::env::var("LARP_TEST_PICTURE").unwrap();
    let size = [1280, 720];
    let texels: Vec<u32> = std::fs::read(&path).unwrap().chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    assert_eq!(texels.len(), 1280 * 720);
    // `LARP_TEST_WHITE`: it is for a screen in HDR, white being so many nits.
    let white = std::env::var("LARP_TEST_WHITE").map_or(0.0, |n| n.parse().unwrap());
    let format = if white > 0.0 { DXGI_FORMAT_R10G10B10A2_UNORM } else { PLAIN };
    let under = texture(&gpu, size, format, |x, y| texels[(y * 1280 + x) as usize]);
    // `LARP_TEST_WHEELS`: wheels in it, each `x y reach turned tilted`, in texels and degrees, a semicolon between them.
    let said = std::env::var("LARP_TEST_WHEELS").unwrap_or_default();
    let said: Vec<Vec<f32>> = said.split(';').map(|w| w.split_whitespace().map(|n| n.parse().unwrap()).collect()).filter(|w: &Vec<f32>| w.len() == 5).collect();
    let view = turning::tests::looks_ahead([0.0; 3], 1280.0 / 720.0);
    let put: Vec<wheels::Wheel> = said.iter().map(|w| {
        // (A reach of 0.35 metres; half the height is half the distance.)
        let away = 0.35 * 720.0 / w[2];
        let (turned, tilted) = (w[3].to_radians(), w[4].to_radians());
        let axle = [turned.sin() * tilted.cos(), turned.cos() * tilted.cos(), tilted.sin()];
        // (The place said is that of its face.)
        let face = [(w[0] - 640.0) / 720.0 * away, away, (360.0 - w[1]) / 720.0 * away];
        let side = if (0..3).map(|n| axle[n] * face[n]).sum::<f32>() > 0.0 { 1.0 } else { -1.0 };
        wheels::Wheel { middle: [0, 1, 2].map(|n| face[n] + side * 0.3 * 0.35 * axle[n]), reach: 0.35, axle, wide: 0.6 * 0.35, up: [0.0, 0.0, 1.0] }
    }).collect();
    // Or `LARP_TEST_DEPTH`: how far away each texel is, and one wheel in it: `LARP_TEST_WHEEL`, its middle, reach, axle, width and what is up.
    let file = std::env::var("LARP_TEST_DEPTH").ok().map(|path| {
        let away: Vec<f32> = std::fs::read(path).unwrap().chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let one = std::env::var("LARP_TEST_WHEEL").unwrap_or("0 5 0 0.3 0 1 0 0.2 0 0 1".to_owned());
        let n: Vec<f32> = one.split_whitespace().map(|n| n.parse().unwrap()).collect();
        (away, wheels::Wheel { middle: [n[0], n[1], n[2]], reach: n[3], axle: [n[4], n[5], n[6]], wide: n[7], up: [n[8], n[9], n[10]] })
    });
    let put = file.as_ref().map_or(put, |(_, wheel)| vec![*wheel]);
    // The scene's depth: each wheel's face where it is seen, and nothing else.
    let deep = texture(&gpu, size, DXGI_FORMAT_R32_FLOAT, |x, y| {
        if let Some((away, _)) = &file {
            return (0.1 * 1000.0 / 999.9 / away[(y * 1280 + x) as usize] - 0.1 / 999.9).max(0.0).to_bits();
        }
        let ray = [(x as f32 - 639.5) / 720.0, 1.0, (359.5 - y as f32) / 720.0];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let hit = put.iter().find_map(|w| {
            let axle = if dot(w.axle, w.middle) > 0.0 { w.axle.map(|n| -n) } else { w.axle };
            let face = [0, 1, 2].map(|n| w.middle[n] + 0.3 * w.reach * axle[n]);
            let t = dot(face, axle) / dot(ray, axle);
            let from = [0, 1, 2].map(|n| ray[n] * t - face[n]);
            (dot(from, from).sqrt() < w.reach).then_some(t)
        });
        hit.map_or(0, |away| (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).to_bits())
    });
    // Or a car that goes, `LARP_TEST_CAR`: how, the room it takes, and its wheels; with a depth smaller than the picture, as an upscaler has it.
    let car = std::env::var("LARP_TEST_CAR").ok().map(|said| {
        let n: Vec<f32> = said.split_whitespace().map(|n| n.parse().unwrap()).collect();
        let three = |i: usize| [n[i], n[i + 1], n[i + 2]];
        let body = wheels::Body { middle: three(3), to_side: three(6), to_front: three(9), to_roof: three(12) };
        let wheel = |w: &[f32]| wheels::Wheel { middle: [w[0], w[1], w[2]], reach: w[3], axle: [w[4], w[5], w[6]], wide: w[7], up: [w[8], w[9], w[10]] };
        wheels::Car { wheels: n[15..].chunks_exact(11).map(wheel).collect(), goes: three(0), body: Some(body) }
    });
    let small = [800u32, 450];
    // `LARP_TEST_JITTER`: how far off its place the depth is, in its own texels, as an upscaler wants it.
    let jitter = std::env::var("LARP_TEST_JITTER").ok().map_or([0.0; 2], |said| {
        let n: Vec<f32> = said.split_whitespace().map(|n| n.parse().unwrap()).collect();
        [n[0], n[1]]
    });
    let away = std::env::var("LARP_TEST_DEPTH").ok().map(|path| std::fs::read(path).unwrap());
    // `LARP_TEST_FRAMES`: so many pictures one after the other, the depth of each off its place by something else, of which the last is kept.
    let frames: u32 = std::env::var("LARP_TEST_FRAMES").map_or(1, |n| n.parse().unwrap());
    let part_of = |mut n: u32, by: u32| {
        let (mut sum, mut one) = (0.0, 1.0 / by as f32);
        while n > 0 {
            sum += (n % by) as f32 * one;
            n /= by;
            one /= by as f32;
        }
        sum - 0.5
    };
    let each: Vec<(Turning, Option<Mirrors>)> = (0..frames).map(|frame| {
    let jitter = if frame == 0 { jitter } else { [part_of(frame, 2), part_of(frame, 3)] };
    let taken_at = move |x: u32, y: u32| {
        let one = |n: u32, off: f32, last: f32| ((n as f32 + 0.5 - off) * 1.6).clamp(0.0, last) as usize;
        one(y, jitter[1], 719.0) * 1280 + one(x, jitter[0], 1279.0)
    };
    let less = car.as_ref().map(|_| {
        texture(&gpu, small, DXGI_FORMAT_R32_FLOAT, |x, y| {
            let i = 4 * taken_at(x, y);
            let away = f32::from_le_bytes(away.as_ref().unwrap()[i..i + 4].try_into().unwrap());
            (0.1 * 1000.0 / 999.9 / away - 0.1 / 999.9).max(0.0).to_bits()
        })
    });
    let taken = std::env::var("LARP_TEST_TAKEN").map_or(0.025, |n| n.parse().unwrap());
    let turning = match (&car, &less) {
        // (`LARP_TEST_UNTOLD=1`: nobody says so.)
        (Some(car), Some(less)) => Turning {
            jitter: if std::env::var("LARP_TEST_UNTOLD").is_ok() { [0.0; 2] } else { jitter },
            ..turning::tests::past_it(&less.resource, DXGI_FORMAT_R32_FLOAT, small, &view, car, taken)
        },
        _ => turning::tests::of(&deep.resource, DXGI_FORMAT_R32_FLOAT, size, &view, &put),
    };
    // And beside the depth, if it is there, what is known of what the car mirrors (four half floats each, and one).
    let base = std::env::var("LARP_TEST_DEPTH").ok().and_then(|path| path.strip_suffix(".away").map(str::to_owned));
    let of = |kind: &str| std::fs::read(format!("{}.{kind}", base.as_deref()?)).ok();
    let mirrors = less.as_ref().and_then(|_| Some([of("normals")?, of("shine")?, of("paint")?, of("far")?])).map(|all| {
        // (`LARP_TEST_NOISE`: how far off single rays are, as a game's are that has one for each texel: by so much of how far away it is, some
        // of them meeting nothing, and what they leave from by a little.)
        let noise: f32 = std::env::var("LARP_TEST_NOISE").map_or(0.0, |n| n.parse().unwrap());
        let one = |i: usize, bytes: usize, format| {
            wide_texels(&gpu, small, format, bytes, |x, y| {
                let at = bytes * taken_at(x, y);
                let mut is = all[i][at..at + bytes].to_vec();
                let mut n = (x + 1).wrapping_mul(0x9E37_79B1) ^ (y + 1).wrapping_mul(0x85EB_CA77) ^ (i as u32 + 1 + 4 * frame).wrapping_mul(0xC2B2_AE3D);
                let mut any = || {
                    n ^= n << 13;
                    n ^= n >> 17;
                    n ^= n << 5;
                    n as f32 / u32::MAX as f32
                };
                (any(), any());
                if noise > 0.0 {
                    for half in is.chunks_exact_mut(2) {
                        let was = half_to(u16::from_le_bytes([half[0], half[1]]));
                        let now = match i {
                            0 => was + 0.02 * (any() - 0.5),
                            3 if any() < 0.2 => 0.0,
                            3 => (was * (2.0 * noise * (any() - 0.5)).exp()).min(65000.0),
                            _ => was,
                        };
                        half.copy_from_slice(&half_of(now).to_le_bytes());
                    }
                }
                is
            })
        };
        let wide = DXGI_FORMAT_R16G16B16A16_FLOAT;
        // (How far away the glass is, and all else.)
        let glass = of("glass").map(|away| {
            wide_texels(&gpu, small, DXGI_FORMAT_R32_FLOAT, 4, |x, y| {
                let i = 4 * taken_at(x, y);
                let away = f32::from_le_bytes(away[i..i + 4].try_into().unwrap());
                (0.1 * 1000.0 / 999.9 / away - 0.1f32 / 999.9).max(0.0).to_le_bytes().to_vec()
            })
        });
        Mirrors { size: small, faces: one(0, 8, wide), shine: one(1, 8, wide), paint: one(2, 8, wide), far: one(3, 2, DXGI_FORMAT_R16_FLOAT), glass }
    });
    (turning, mirrors)
    }).collect();
    let draw = |look: Look| {
        let mut draw = draw_each(&gpu, format, size);
        each.iter().map(|(turning, mirrors)| draw(white, &under, look, Some(turning), mirrors.as_ref())).last().unwrap()
    };
    let moods = (0..8).map(|mood| (format!("mood{mood}"), Look { mood, ..ALL_OF_IT }));
    let others = [
        ("clarity", Look { clarity: 1.0, ..ALL_OF_IT }),
        ("vibrance", Look { vibrance: 1.0, ..ALL_OF_IT }),
        ("fade", Look { fade: 1.0, ..ALL_OF_IT }),
        ("halo", Look { halo: 1.0, ..ALL_OF_IT }),
        ("blur1", Look { blur: 1, ..ALL_OF_IT }),
        ("blur2", Look { blur: 2, ..ALL_OF_IT }),
        ("hexagon", Look { blur: 1, bokeh: 1, level: 0.95, ..ALL_OF_IT }),
        ("octagon", Look { blur: 1, bokeh: 2, level: 0.95, ..ALL_OF_IT }),
        ("star", Look { blur: 1, bokeh: 3, level: 0.95, ..ALL_OF_IT }),
        ("heart", Look { blur: 1, bokeh: 4, level: 0.95, ..ALL_OF_IT }),
        ("streaks0", Look { streaks: 1.0, ..ALL_OF_IT }),
        ("streaks1", Look { streaks: 1.0, streak_colour: 1, ..ALL_OF_IT }),
        ("streaks2", Look { streaks: 1.0, streak_colour: 2, ..ALL_OF_IT }),
        ("bars", Look { bars: 2.39, ..ALL_OF_IT }),
        ("tape", Look { tape: 1.0, ..ALL_OF_IT }),
        ("spin30", Look { spin: 0.3 * 1.75, ..ALL_OF_IT }),
        ("spin60", Look { spin: 0.6 * 1.75, ..ALL_OF_IT }),
        ("spin", Look { spin: 1.75, ..ALL_OF_IT }),
        ("tape50", Look { tape: 0.5, ..ALL_OF_IT }),
        ("rush", Look { rush: 1.0, ..ALL_OF_IT }),
        ("light", Look { light: 1.5, ..ALL_OF_IT }),
        ("dark", Look { light: -1.5, ..ALL_OF_IT }),
    ];
    let glasses = (1..7).map(|mono| (format!("glass{mono}"), Look { mono, ..ALL_OF_IT }));
    let tones = (1..6).map(|tones| (format!("tones{tones}"), Look { tones, ..ALL_OF_IT }));
    let leaks = (1..5).map(|leak| (format!("leak{leak}"), Look { leak, ..ALL_OF_IT }));
    let moods = moods.chain(glasses).chain(tones).chain(leaks);
    // `LARP_TEST_ONLY`: the names of those that are wanted.
    let only = std::env::var("LARP_TEST_ONLY").ok();
    let wanted = |name: &str| only.as_ref().is_none_or(|only| only.split_whitespace().any(|one| one == name));
    for (name, look) in moods.chain(others.map(|(name, look)| (name.to_owned(), look))).filter(|(name, _)| wanted(name)) {
        let shot = draw(look);
        let out: Vec<u8> = (0..720).flat_map(|y| (0..1280).map(move |x| (x, y))).flat_map(|(x, y)| at(&shot, x, y).to_le_bytes()).collect();
        std::fs::write(format!("{path}.{name}"), out).unwrap();
    }
}
