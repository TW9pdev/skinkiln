//! Extracts the 64x64 skin from the 768x768 sheet drawn by Sking.
//!
//! The top-left quarter of the sheet is the unfolded skin, at 6 px per texel.
//! A transparent texel is drawn there as a small white square on a plain ground.
//!
//! Derived from EntropyDrop/entropydrop_gpu_worker (AGPL-3.0), rewritten in Rust
//! and modified in December 2026: faded and half-drawn transparency markers are also removed.
//! https://github.com/EntropyDrop/entropydrop_gpu_worker

use std::io::Cursor;

pub const SIZE: usize = 64;
/// Largest image the app handles: a photo ready for the model, or a sheet.
const MAX_PIXELS: u64 = 768 * 768;
const CELL: usize = 6;

pub type Rgba = [u8; 4];
pub type Skin = Vec<Rgba>;

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgba>,
}

struct Part {
    base: (usize, usize),
    overlay: (usize, usize),
    /// width, height, depth
    dims: (usize, usize, usize),
}

const PARTS: [Part; 6] = [
    Part { base: (0, 0), overlay: (32, 0), dims: (8, 8, 8) },      // head
    Part { base: (16, 16), overlay: (16, 32), dims: (8, 12, 4) },  // body
    Part { base: (40, 16), overlay: (40, 32), dims: (4, 12, 4) },  // right arm
    Part { base: (32, 48), overlay: (48, 48), dims: (4, 12, 4) },  // left arm
    Part { base: (0, 16), overlay: (0, 32), dims: (4, 12, 4) },    // right leg
    Part { base: (16, 48), overlay: (0, 48), dims: (4, 12, 4) },   // left leg
];

/// Visits every texel of a part, by face priority (front, back, top, bottom, left,
/// right), with the voxel (x, depth, height) it colours.
fn visit(
    origin: (usize, usize),
    (w, h, d): (usize, usize, usize),
    mut f: impl FnMut((usize, usize), (usize, usize, usize)),
) {
    let (u, v) = origin;
    let mut face = |x0: usize, y0: usize, fw: usize, fh: usize, voxel: &dyn Fn(usize, usize) -> (usize, usize, usize)| {
        for dy in 0..fh {
            for dx in 0..fw {
                f((x0 + dx, y0 + dy), voxel(dx, dy));
            }
        }
    };
    face(u + d, v + d, w, h, &|x, y| (x, 0, h - 1 - y));
    face(u + 2 * d + w, v + d, w, h, &|x, y| (w - 1 - x, d - 1, h - 1 - y));
    face(u + d, v, w, d, &|x, y| (x, d - 1 - y, h - 1));
    face(u + d + w, v, w, d, &|x, y| (x, d - 1 - y, 0));
    face(u + d + w, v + d, d, h, &|x, y| (w - 1, x, h - 1 - y));
    face(u, v + d, d, h, &|x, y| (0, d - 1 - x, h - 1 - y));
}

fn distance(a: Rgba, b: Rgba) -> f32 {
    let d = |i: usize| (a[i] as f32 - b[i] as f32).powi(2);
    0.299 * d(0) + 0.587 * d(1) + 0.114 * d(2)
}

fn is_transparent_marker(sheet: &Image, tx: usize, ty: usize, background: Rgba) -> bool {
    let at = |x: usize, y: usize| sheet.pixels[(ty * CELL + y) * sheet.width + tx * CELL + x];
    let white = [255, 255, 255, 255];
    let centre = [(2, 2), (2, 3), (3, 3), (3, 2)].iter().any(|&(x, y)| distance(at(x, y), white) < 3000.0);
    let border = [(1, 1), (4, 4), (1, 4), (4, 1)].iter().any(|&(x, y)| distance(at(x, y), background) < 2000.0);
    centre && border
}

/// Marker too faint to see: the cell has the colour of the sheet's ground. A real
/// grey (hair, armour) usually sits on a grey base as well, so it is kept.
fn is_faded_marker(color: Rgba, under: Rgba, background: Rgba) -> bool {
    let gap = |a: Rgba, b: Rgba| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap();
    gap(color, background) <= 30 && gap(color, under) > 40
}

/// Marker drawn halfway, next to hair for instance: the centre is lighter than the corners.
fn is_half_marker(sheet: &Image, tx: usize, ty: usize) -> bool {
    let light = |(x, y): (usize, usize)| {
        let p = sheet.pixels[(ty * CELL + y) * sheet.width + tx * CELL + x];
        0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
    };
    let centre = [(2, 2), (3, 2), (2, 3), (3, 3)].map(light).iter().sum::<f32>() / 4.0;
    let mut corners = [(1, 1), (4, 1), (1, 4), (4, 4)].map(light);
    corners.sort_by(f32::total_cmp);
    centre - (corners[1] + corners[2]) / 2.0 > 30.0
}

/// Cell half covered by the sheet's ground: its colour lies between the base and the ground.
/// Real greys can look the same, so only the cells that stand alone are dropped.
fn is_blend(color: Rgba, under: Rgba, background: Rgba) -> bool {
    let to = |c: Rgba| [0, 1, 2].map(|i| c[i] as f32 - under[i] as f32);
    let (whole, part) = (to(background), to(color));
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let share = dot(part, whole) / dot(whole, whole).max(1.0);
    let off = (0..3).map(|i| (share * whole[i] - part[i]).abs()).fold(0.0, f32::max);
    whole.iter().any(|v| v.abs() > 40.0) && (0.3..=1.3).contains(&share) && off <= 22.0
}

/// Removes the cells that fewer than two neighbours of the same colour support.
fn drop_lone_cells(skin: &mut Skin, cells: &[(usize, usize)], in_part: &[bool]) {
    let lone: Vec<usize> = cells
        .iter()
        .filter(|&&(x, y)| {
            let color = skin[y * SIZE + x];
            let same = |x: usize, y: usize| {
                x < SIZE && y < SIZE && in_part[y * SIZE + x] && {
                    let c = skin[y * SIZE + x];
                    c[3] != 0 && (0..3).all(|i| c[i].abs_diff(color[i]) <= 22)
                }
            };
            let around = [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))];
            around.iter().filter(|&&(x, y)| same(x, y)).count() < 2
        })
        .map(|&(x, y)| y * SIZE + x)
        .collect();
    for i in lone {
        skin[i] = [0; 4];
    }
}

/// Mean of the central 4x4 pixels: avoids edges blended with the neighbours.
fn cell_color(sheet: &Image, tx: usize, ty: usize) -> Rgba {
    let mut sum = [0u32; 3];
    for y in 1..5 {
        for x in 1..5 {
            let p = sheet.pixels[(ty * CELL + y) * sheet.width + tx * CELL + x];
            for i in 0..3 {
                sum[i] += p[i] as u32;
            }
        }
    }
    [((sum[0] + 8) / 16) as u8, ((sum[1] + 8) / 16) as u8, ((sum[2] + 8) / 16) as u8, 255]
}

pub fn extract(sheet: &Image) -> Result<Skin, String> {
    if sheet.width != 768 || sheet.height != 768 {
        return Err(format!("unexpected sheet size: {}x{}", sheet.width, sheet.height));
    }
    let background = sheet.pixels[0];
    let mut skin = vec![[0u8; 4]; SIZE * SIZE];
    for part in &PARTS {
        visit(part.base, part.dims, |(x, y), _| skin[y * SIZE + x] = cell_color(sheet, x, y));
        let (mut blends, mut in_part) = (Vec::new(), vec![false; SIZE * SIZE]);
        visit(part.overlay, part.dims, |(x, y), _| {
            in_part[y * SIZE + x] = true;
            let color = cell_color(sheet, x, y);
            let (bx, by) = (x + part.base.0 - part.overlay.0, y + part.base.1 - part.overlay.1);
            let under = skin[by * SIZE + bx];
            // On the face, grey over skin is a beard or glasses.
            let on_face = (40..48).contains(&x) && (8..16).contains(&y);
            let faded = !on_face && (is_faded_marker(color, under, background) || is_half_marker(sheet, x, y));
            if !is_transparent_marker(sheet, x, y, background) && !faded {
                skin[y * SIZE + x] = color;
                if !on_face && is_blend(color, under, background) {
                    blends.push((x, y));
                }
            }
        });
        drop_lone_cells(&mut skin, &blends, &in_part);
        close_overlay_edges(&mut skin, part);
    }
    Ok(skin)
}

/// An edge voxel shows on several faces. If one is painted and another is empty,
/// its colour is copied so that no hole is left.
fn close_overlay_edges(skin: &mut Skin, part: &Part) {
    let (w, h, d) = part.dims;
    let index = |(x, y, z): (usize, usize, usize)| (z * d + y) * w + x;
    let mut colors: Vec<Option<Rgba>> = vec![None; w * h * d];
    visit(part.overlay, part.dims, |(x, y), voxel| {
        let c = skin[y * SIZE + x];
        if c[3] != 0 {
            colors[index(voxel)].get_or_insert(c);
        }
    });
    visit(part.overlay, part.dims, |(x, y), voxel| {
        if let (0, Some(c)) = (skin[y * SIZE + x][3], colors[index(voxel)]) {
            skin[y * SIZE + x] = c;
        }
    });
}

pub fn read_png(bytes: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    // Checked before reserving memory: a tiny file can claim a huge size.
    let (width, height) = decoder.read_header_info().map_err(|e| e.to_string())?.size();
    if width as u64 * height as u64 > MAX_PIXELS {
        return Err(format!("image too large: {width}x{height}"));
    }
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    let data = &data[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgba => data.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::Rgb => data.chunks_exact(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        other => return Err(format!("unsupported PNG format: {other:?}")),
    };
    Ok(Image { width: info.width as usize, height: info.height as usize, pixels })
}

pub fn write_png(skin: &Skin) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, SIZE as u32, SIZE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(skin.as_flattened()).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Rgba = [128, 128, 128, 255];

    fn blank_sheet() -> Image {
        let mut sheet = Image { width: 768, height: 768, pixels: vec![GREY; 768 * 768] };
        for ty in 0..SIZE {
            for tx in 0..SIZE {
                fill(&mut sheet, tx, ty, 2..4, [255, 255, 255, 255]);
            }
        }
        sheet
    }

    fn fill(sheet: &mut Image, tx: usize, ty: usize, r: std::ops::Range<usize>, c: Rgba) {
        for y in r.clone() {
            for x in r.clone() {
                sheet.pixels[(ty * CELL + y) * 768 + tx * CELL + x] = c;
            }
        }
    }

    #[test]
    fn base_is_opaque_and_the_rest_is_empty() {
        let skin = extract(&blank_sheet()).unwrap();
        // 6 parts: 384 + 352 + 4 * 224 base texels
        assert_eq!(skin.iter().filter(|p| p[3] == 255).count(), 384 + 352 + 4 * 224);
        assert_eq!(skin[8 * SIZE + 40][3], 0, "empty head overlay");
        assert_eq!(skin[0][3], 0, "unused area");
    }

    #[test]
    fn painted_overlay_edge_is_closed_on_the_neighbour_face() {
        let mut sheet = blank_sheet();
        // top-left corner of the front of the hat
        fill(&mut sheet, 40, 8, 0..6, [200, 30, 30, 255]);
        let skin = extract(&sheet).unwrap();
        assert_eq!(skin[8 * SIZE + 40], [200, 30, 30, 255]);
        assert_eq!(skin[8 * SIZE + 39], [200, 30, 30, 255], "right face");
        assert_eq!(skin[7 * SIZE + 40], [200, 30, 30, 255], "top");
        assert_eq!(skin[8 * SIZE + 41][3], 0);
    }

    #[test]
    fn white_clothes_are_not_mistaken_for_transparency() {
        let mut sheet = blank_sheet();
        fill(&mut sheet, 44, 12, 0..6, [255, 255, 255, 255]);
        assert_eq!(extract(&sheet).unwrap()[12 * SIZE + 44], [255, 255, 255, 255]);
    }

    #[test]
    fn background_grey_is_dropped_only_over_another_colour() {
        let mut sheet = blank_sheet();
        // blue sleeve (base) under a grey cell of the right arm overlay
        fill(&mut sheet, 45, 24, 0..6, [30, 80, 190, 255]);
        fill(&mut sheet, 45, 40, 0..6, [145, 145, 145, 255]);
        // grey hair on a grey head
        fill(&mut sheet, 12, 12, 0..6, [120, 120, 118, 255]);
        fill(&mut sheet, 44, 12, 0..6, [140, 140, 138, 255]);
        // grey beard on skin
        fill(&mut sheet, 11, 14, 0..6, [240, 190, 160, 255]);
        fill(&mut sheet, 43, 14, 0..6, [130, 130, 130, 255]);
        let skin = extract(&sheet).unwrap();
        assert_eq!(skin[14 * SIZE + 43], [130, 130, 130, 255], "beard kept");
        assert_eq!(skin[40 * SIZE + 45][3], 0, "stray grey removed");
        assert_eq!(skin[12 * SIZE + 44], [140, 140, 138, 255], "real grey kept");
    }

    #[test]
    fn half_drawn_cells_are_dropped_and_grey_areas_kept() {
        let mut sheet = blank_sheet();
        // dark hair under the back of the hat
        for (tx, ty) in (24..32).flat_map(|x| (8..16).map(move |y| (x, y))) {
            fill(&mut sheet, tx, ty, 0..6, [40, 34, 32, 255]);
        }
        // a marker that is only half white, then a cell half covered by the ground
        fill(&mut sheet, 57, 10, 0..6, [70, 66, 64, 255]);
        fill(&mut sheet, 57, 10, 2..4, [150, 150, 150, 255]);
        fill(&mut sheet, 60, 10, 0..6, [84, 80, 79, 255]);
        // a real grey patch, 2 x 2
        for (tx, ty) in [(58, 13), (59, 13), (58, 14), (59, 14)] {
            fill(&mut sheet, tx, ty, 0..6, [84, 80, 79, 255]);
        }
        let skin = extract(&sheet).unwrap();
        assert_eq!(skin[10 * SIZE + 57][3], 0, "half marker");
        assert_eq!(skin[10 * SIZE + 60][3], 0, "lone blend");
        assert_eq!(skin[13 * SIZE + 58], [84, 80, 79, 255], "grey patch kept");
    }

    #[test]
    fn huge_png_is_refused() {
        let mut file = Vec::new();
        // The header is enough: no pixel follows.
        drop(png::Encoder::new(&mut file, 300_000, 300_000).write_header().unwrap());
        assert!(read_png(&file).err().unwrap().contains("too large"));
    }

    #[test]
    fn png_round_trip() {
        let skin = extract(&blank_sheet()).unwrap();
        let back = read_png(&write_png(&skin).unwrap()).unwrap();
        assert_eq!((back.width, back.height), (64, 64));
        assert_eq!(back.pixels, skin);
    }
}
