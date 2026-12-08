//! Zero-API-Key local artwork lookup & procedural card renderer (`<id>p.png`, `<id>.png`, `_hero.png`, `_logo.png`, `_icon.png`).

use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use warp_win::pe::{ExtractedIcon, extract_best_pe_icon};
use warp_win::sha256_hex;

use crate::SteamError;
use crate::scanner::LocalArtworkCandidates;

/// Embedded SIL Open Font License Vietnamese-capable font (`BeVietnamPro-Medium.ttf`).
pub const EMBEDDED_FONT_BYTES: &[u8] =
    include_bytes!("../../../../assets/fonts/BeVietnamPro-Medium.ttf");

/// Complete 5-file Steam Grid artwork bundle stored in `./data/cache/art/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedArtSet {
    pub poster_path: PathBuf,
    pub grid_path: PathBuf,
    pub hero_path: PathBuf,
    pub logo_path: PathBuf,
    pub icon_path: PathBuf,
    pub art_sha256: String,
}

impl GeneratedArtSet {
    /// Returns `(grid_file_name, source_path)` pairs for copying into `Steam/userdata/<id>/config/grid/`.
    #[must_use]
    pub fn grid_files(&self, appid_u32: u32) -> Vec<(String, &Path)> {
        vec![
            (format!("{appid_u32}p.png"), self.poster_path.as_path()),
            (format!("{appid_u32}.png"), self.grid_path.as_path()),
            (format!("{appid_u32}_hero.png"), self.hero_path.as_path()),
            (format!("{appid_u32}_logo.png"), self.logo_path.as_path()),
            (format!("{appid_u32}_icon.png"), self.icon_path.as_path()),
        ]
    }
}

/// Ensures all 5 Steam Grid PNG assets exist in `cache_art_dir` using local covers + PE icon + procedural rendering.
pub fn ensure_game_artwork(
    appid_u32: u32,
    game_name: &str,
    exe_path: &Path,
    custom_cover: Option<&Path>,
    local_art: &LocalArtworkCandidates,
    cache_art_dir: &Path,
) -> Result<GeneratedArtSet, SteamError> {
    std::fs::create_dir_all(cache_art_dir)?;

    let poster_path = cache_art_dir.join(format!("{appid_u32}p.png"));
    let grid_path = cache_art_dir.join(format!("{appid_u32}.png"));
    let hero_path = cache_art_dir.join(format!("{appid_u32}_hero.png"));
    let logo_path = cache_art_dir.join(format!("{appid_u32}_logo.png"));
    let icon_path = cache_art_dir.join(format!("{appid_u32}_icon.png"));

    let icon_opt = load_preferred_icon(local_art.icon.as_deref(), exe_path);
    let accent = icon_opt
        .as_ref()
        .map(extract_dominant_accent)
        .unwrap_or([62, 114, 232]);
    let font = FontRef::try_from_slice(EMBEDDED_FONT_BYTES)
        .map_err(|e| SteamError::Sync(format!("embedded font load failed: {e}")))?;

    // 1. Poster (`600x900`)
    let poster_img = if let Some(cover) = custom_cover.or(local_art.poster_or_cover.as_deref()) {
        load_and_cover_crop(cover, 600, 900).unwrap_or_else(|| {
            render_procedural_poster(600, 900, accent, icon_opt.as_ref(), game_name, &font)
        })
    } else {
        render_procedural_poster(600, 900, accent, icon_opt.as_ref(), game_name, &font)
    };
    save_png(&poster_path, &poster_img)?;

    // 2. Horizontal Grid (`920x430`)
    let grid_img = if let Some(grid_src) = local_art.banner_or_grid.as_deref().or(custom_cover) {
        load_and_cover_crop(grid_src, 920, 430).unwrap_or_else(|| {
            render_procedural_wide(920, 430, accent, icon_opt.as_ref(), game_name, &font)
        })
    } else {
        render_procedural_wide(920, 430, accent, icon_opt.as_ref(), game_name, &font)
    };
    save_png(&grid_path, &grid_img)?;

    // 3. Hero Banner (`1920x620`)
    let hero_img = if let Some(hero_src) = local_art
        .hero
        .as_deref()
        .or(local_art.banner_or_grid.as_deref())
    {
        load_and_cover_crop(hero_src, 1920, 620).unwrap_or_else(|| {
            render_procedural_hero(1920, 620, accent, icon_opt.as_ref(), &font, game_name)
        })
    } else {
        render_procedural_hero(1920, 620, accent, icon_opt.as_ref(), &font, game_name)
    };
    save_png(&hero_path, &hero_img)?;

    // 4. Transparent Logo (`640x240`)
    let logo_img = if let Some(logo_src) = local_art.logo.as_deref() {
        load_and_fit_contain(logo_src, 640, 240).unwrap_or_else(|| {
            render_procedural_logo(640, 240, accent, icon_opt.as_ref(), game_name, &font)
        })
    } else {
        render_procedural_logo(640, 240, accent, icon_opt.as_ref(), game_name, &font)
    };
    save_png(&logo_path, &logo_img)?;

    // 5. High-Res Icon (`256x256`)
    let icon_img = render_icon_256(icon_opt.as_ref(), accent, game_name, &font);
    save_png(&icon_path, &icon_img)?;

    let mut hash_input = Vec::new();
    for p in [&poster_path, &grid_path, &hero_path, &logo_path, &icon_path] {
        hash_input.extend_from_slice(&std::fs::read(p)?);
    }
    let art_sha256 = sha256_hex(&hash_input);

    Ok(GeneratedArtSet {
        poster_path,
        grid_path,
        hero_path,
        logo_path,
        icon_path,
        art_sha256,
    })
}

fn load_preferred_icon(local_icon: Option<&Path>, exe_path: &Path) -> Option<ExtractedIcon> {
    if let Some(p) = local_icon
        && let Ok(img) = image::open(p)
    {
        let rgba = img.to_rgba8();
        return Some(ExtractedIcon {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        });
    }
    if exe_path.exists() {
        return extract_best_pe_icon(exe_path).ok().flatten();
    }
    None
}

fn load_and_cover_crop(path: &Path, target_w: u32, target_h: u32) -> Option<RgbaImage> {
    let img = image::open(path).ok()?.to_rgba8();
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 {
        return None;
    }
    let scale = (target_w as f32 / sw as f32).max(target_h as f32 / sh as f32);
    let rw = ((sw as f32 * scale).round() as u32).max(target_w);
    let rh = ((sh as f32 * scale).round() as u32).max(target_h);
    let resized = imageops::resize(&img, rw, rh, FilterType::CatmullRom);
    let cx = (rw - target_w) / 2;
    let cy = (rh - target_h) / 2;
    Some(imageops::crop_imm(&resized, cx, cy, target_w, target_h).to_image())
}

fn load_and_fit_contain(path: &Path, max_w: u32, max_h: u32) -> Option<RgbaImage> {
    let img = image::open(path).ok()?.to_rgba8();
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 {
        return None;
    }
    let scale = (max_w as f32 / sw as f32).min(max_h as f32 / sh as f32);
    let rw = ((sw as f32 * scale).round() as u32).max(1);
    let rh = ((sh as f32 * scale).round() as u32).max(1);
    let resized = imageops::resize(&img, rw, rh, FilterType::Lanczos3);
    let mut canvas = RgbaImage::from_pixel(max_w, max_h, Rgba([0, 0, 0, 0]));
    imageops::overlay(
        &mut canvas,
        &resized,
        i64::from((max_w - rw) / 2),
        i64::from((max_h - rh) / 2),
    );
    Some(canvas)
}

fn save_png(path: &Path, img: &RgbaImage) -> Result<(), SteamError> {
    let mut buf = Vec::new();
    let dyn_img = DynamicImage::ImageRgba8(img.clone());
    dyn_img.write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)?;
    warp_win::atomic_write_bytes(path, &buf)?;
    Ok(())
}

fn extract_dominant_accent(icon: &ExtractedIcon) -> [u8; 3] {
    let mut r_sum: u64 = 0;
    let mut g_sum: u64 = 0;
    let mut b_sum: u64 = 0;
    let mut weight_sum: u64 = 0;

    for px in icon.rgba.chunks_exact(4) {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a < 128 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = max_c - min_c;
        if max_c < 25 || sat < 18 {
            continue;
        }
        let w = u64::from(sat) + 16;
        r_sum += u64::from(r) * w;
        g_sum += u64::from(g) * w;
        b_sum += u64::from(b) * w;
        weight_sum += w;
    }

    if weight_sum == 0 {
        return [68, 122, 238];
    }
    [
        (r_sum / weight_sum) as u8,
        (g_sum / weight_sum) as u8,
        (b_sum / weight_sum) as u8,
    ]
}

fn render_gradient_backdrop(w: u32, h: u32, accent: [u8; 3]) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let dark_base = [14.0f32, 17.0f32, 26.0f32];

    for y in 0..h {
        let ny = y as f32 / hf;
        for x in 0..w {
            let nx = x as f32 / wf;
            let dx = nx - 0.5;
            let dy = ny - 0.36;
            let radial = (1.0 - (dx * dx + dy * dy).sqrt() * 1.45).clamp(0.0, 1.0);
            let diag = ((nx * 0.45 + (1.0 - ny) * 0.55) * 0.55).clamp(0.0, 1.0);
            let glow = (radial * 0.58 + diag * 0.28).clamp(0.0, 0.85);

            let r = (dark_base[0] * (1.0 - glow) + accent[0] as f32 * glow * 0.85).clamp(0.0, 255.0)
                as u8;
            let g = (dark_base[1] * (1.0 - glow) + accent[1] as f32 * glow * 0.85).clamp(0.0, 255.0)
                as u8;
            let b = (dark_base[2] * (1.0 - glow) + accent[2] as f32 * glow * 0.95).clamp(0.0, 255.0)
                as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img
}

fn overlay_icon_with_shadow(
    canvas: &mut RgbaImage,
    icon: &ExtractedIcon,
    center_x: i64,
    center_y: i64,
    target_size: u32,
) {
    let Some(src) = RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone()) else {
        return;
    };
    let scaled = imageops::resize(&src, target_size, target_size, FilterType::Lanczos3);
    let x0 = center_x - i64::from(target_size / 2);
    let y0 = center_y - i64::from(target_size / 2);

    // Subtle soft drop shadow behind icon.
    let mut shadow = RgbaImage::from_pixel(target_size, target_size, Rgba([0, 0, 0, 0]));
    for (sx, sy, px) in scaled.enumerate_pixels() {
        if px[3] > 0 {
            shadow.put_pixel(
                sx,
                sy,
                Rgba([0, 0, 0, ((u16::from(px[3]) * 110) / 255) as u8]),
            );
        }
    }
    imageops::overlay(canvas, &shadow, x0, y0 + 10);
    imageops::overlay(canvas, &scaled, x0, y0);
}

fn render_procedural_poster(
    w: u32,
    h: u32,
    accent: [u8; 3],
    icon: Option<&ExtractedIcon>,
    title: &str,
    font: &FontRef<'_>,
) -> RgbaImage {
    let mut canvas = render_gradient_backdrop(w, h, accent);
    if let Some(ic) = icon {
        overlay_icon_with_shadow(
            &mut canvas,
            ic,
            i64::from(w / 2),
            i64::from(h) * 38 / 100,
            240,
        );
    }
    draw_centered_wrapped_text(
        &mut canvas,
        font,
        title,
        52.0,
        w as f32 * 0.84,
        (h as f32 * 0.72) as i32,
        Rgba([245, 247, 252, 255]),
    );
    canvas
}

fn render_procedural_wide(
    w: u32,
    h: u32,
    accent: [u8; 3],
    icon: Option<&ExtractedIcon>,
    title: &str,
    font: &FontRef<'_>,
) -> RgbaImage {
    let mut canvas = render_gradient_backdrop(w, h, accent);
    if let Some(ic) = icon {
        overlay_icon_with_shadow(
            &mut canvas,
            ic,
            i64::from(w) * 20 / 100,
            i64::from(h / 2),
            200,
        );
        draw_left_wrapped_text(
            &mut canvas,
            font,
            title,
            52.0,
            (w as f32 * 0.36) as i32,
            w as f32 * 0.56,
            (h as f32 * 0.42) as i32,
            Rgba([245, 247, 252, 255]),
        );
    } else {
        draw_centered_wrapped_text(
            &mut canvas,
            font,
            title,
            56.0,
            w as f32 * 0.84,
            (h as f32 * 0.44) as i32,
            Rgba([245, 247, 252, 255]),
        );
    }
    canvas
}

fn render_procedural_hero(
    w: u32,
    h: u32,
    accent: [u8; 3],
    icon: Option<&ExtractedIcon>,
    font: &FontRef<'_>,
    title: &str,
) -> RgbaImage {
    let mut canvas = render_gradient_backdrop(w, h, accent);
    if let Some(ic) = icon {
        overlay_icon_with_shadow(
            &mut canvas,
            ic,
            i64::from(w) * 78 / 100,
            i64::from(h / 2),
            260,
        );
    }
    draw_left_wrapped_text(
        &mut canvas,
        font,
        title,
        74.0,
        140,
        w as f32 * 0.54,
        (h as f32 * 0.42) as i32,
        Rgba([245, 247, 252, 240]),
    );
    canvas
}

fn render_procedural_logo(
    w: u32,
    h: u32,
    accent: [u8; 3],
    icon: Option<&ExtractedIcon>,
    title: &str,
    font: &FontRef<'_>,
) -> RgbaImage {
    let mut canvas = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
    let text_color = Rgba([
        accent[0].saturating_add(140),
        accent[1].saturating_add(140),
        accent[2].saturating_add(140),
        255,
    ]);
    if let Some(ic) = icon {
        overlay_icon_with_shadow(&mut canvas, ic, 96, i64::from(h / 2), 120);
        draw_left_wrapped_text(
            &mut canvas,
            font,
            title,
            42.0,
            180,
            (w - 200) as f32,
            (h as f32 * 0.42) as i32,
            text_color,
        );
    } else {
        draw_centered_wrapped_text(
            &mut canvas,
            font,
            title,
            46.0,
            w as f32 * 0.9,
            (h as f32 * 0.44) as i32,
            text_color,
        );
    }
    canvas
}

fn render_icon_256(
    icon: Option<&ExtractedIcon>,
    accent: [u8; 3],
    title: &str,
    font: &FontRef<'_>,
) -> RgbaImage {
    if let Some(ic) = icon
        && let Some(src) = RgbaImage::from_raw(ic.width, ic.height, ic.rgba.clone())
    {
        return imageops::resize(&src, 256, 256, FilterType::Lanczos3);
    }
    let mut canvas = render_gradient_backdrop(256, 256, accent);
    let initial = title
        .chars()
        .next()
        .unwrap_or('W')
        .to_uppercase()
        .to_string();
    draw_centered_wrapped_text(
        &mut canvas,
        font,
        &initial,
        120.0,
        220.0,
        82,
        Rgba([255, 255, 255, 255]),
    );
    canvas
}

fn wrap_lines(font: &FontRef<'_>, text: &str, scale: PxScale, max_width: f32) -> Vec<String> {
    let scaled = font.as_scaled(scale);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if measure_line_width(&scaled, &candidate) <= max_width || current.is_empty() {
            current = candidate;
        } else {
            lines.push(current);
            current = word.to_string();
            if lines.len() >= 2 {
                break;
            }
        }
    }
    if !current.is_empty() && lines.len() < 3 {
        lines.push(current);
    }
    lines
}

fn measure_line_width(scaled: &ab_glyph::PxScaleFont<&FontRef<'_>>, text: &str) -> f32 {
    let mut width = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        prev = Some(id);
    }
    width
}

fn draw_centered_wrapped_text(
    canvas: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    font_px: f32,
    max_width: f32,
    start_y: i32,
    color: Rgba<u8>,
) {
    let scale = PxScale::from(font_px);
    let scaled = font.as_scaled(scale);
    let lines = wrap_lines(font, text, scale, max_width);
    let line_height = (font_px * 1.2) as i32;
    for (idx, line) in lines.iter().enumerate() {
        let w = measure_line_width(&scaled, line);
        let x = ((canvas.width() as f32 - w) * 0.5) as i32;
        let y = start_y + (idx as i32) * line_height;
        draw_text_line(
            canvas,
            font,
            scale,
            line,
            x + 2,
            y + 3,
            Rgba([0, 0, 0, 160]),
        );
        draw_text_line(canvas, font, scale, line, x, y, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_left_wrapped_text(
    canvas: &mut RgbaImage,
    font: &FontRef<'_>,
    text: &str,
    font_px: f32,
    start_x: i32,
    max_width: f32,
    start_y: i32,
    color: Rgba<u8>,
) {
    let scale = PxScale::from(font_px);
    let lines = wrap_lines(font, text, scale, max_width);
    let line_height = (font_px * 1.2) as i32;
    for (idx, line) in lines.iter().enumerate() {
        let y = start_y + (idx as i32) * line_height;
        draw_text_line(
            canvas,
            font,
            scale,
            line,
            start_x + 2,
            y + 3,
            Rgba([0, 0, 0, 160]),
        );
        draw_text_line(canvas, font, scale, line, start_x, y, color);
    }
}

fn draw_text_line(
    canvas: &mut RgbaImage,
    font: &FontRef<'_>,
    scale: PxScale,
    text: &str,
    origin_x: i32,
    origin_y: i32,
    color: Rgba<u8>,
) {
    let scaled = font.as_scaled(scale);
    let mut caret_x = origin_x as f32;
    let baseline_y = origin_y as f32 + scaled.ascent();
    let mut prev = None;
    let cw = canvas.width() as i32;
    let ch = canvas.height() as i32;

    for ch_val in text.chars() {
        let glyph_id = scaled.glyph_id(ch_val);
        if let Some(p) = prev {
            caret_x += scaled.kern(p, glyph_id);
        }
        let glyph = glyph_id.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= cw || py >= ch {
                    return;
                }
                let alpha = (coverage * (f32::from(color[3]) / 255.0)).clamp(0.0, 1.0);
                if alpha <= 0.01 {
                    return;
                }
                let dst = canvas.get_pixel_mut(px as u32, py as u32);
                let inv = 1.0 - alpha;
                dst[0] = (f32::from(dst[0]) * inv + f32::from(color[0]) * alpha) as u8;
                dst[1] = (f32::from(dst[1]) * inv + f32::from(color[1]) * alpha) as u8;
                dst[2] = (f32::from(dst[2]) * inv + f32::from(color[2]) * alpha) as u8;
                dst[3] = dst[3].max((alpha * 255.0) as u8);
            });
        }
        caret_x += scaled.h_advance(glyph_id);
        prev = Some(glyph_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_five_procedural_pngs_with_vietnamese_title() {
        let dir = std::env::temp_dir().join(format!("warp_art_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        let exe = if notepad.exists() {
            notepad
        } else {
            Path::new("nonexistent.exe")
        };

        let art = ensure_game_artwork(
            2_147_483_649,
            "Hành Trình Huyền Thoại",
            exe,
            None,
            &LocalArtworkCandidates::default(),
            &dir,
        )
        .expect("procedural art generation");

        assert_eq!(
            image::image_dimensions(&art.poster_path).unwrap(),
            (600, 900)
        );
        assert_eq!(image::image_dimensions(&art.grid_path).unwrap(), (920, 430));
        assert_eq!(
            image::image_dimensions(&art.hero_path).unwrap(),
            (1920, 620)
        );
        assert_eq!(image::image_dimensions(&art.logo_path).unwrap(), (640, 240));
        assert_eq!(image::image_dimensions(&art.icon_path).unwrap(), (256, 256));
        assert_eq!(art.art_sha256.len(), 64);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
