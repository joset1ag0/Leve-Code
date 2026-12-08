//! Imagem desenhada com meios-blocos: cada célula mostra dois pixels (cima e baixo).

use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::RgbaImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

const BG: [u32; 3] = [20, 22, 27];

pub struct Img {
    pub path: PathBuf,
    src: RgbaImage,
    fit: Option<(Rect, RgbaImage)>,
}

pub fn is_image(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
}

impl Img {
    pub fn open(path: PathBuf) -> Result<Img, String> {
        let src = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
        Ok(Img { path, src, fit: None })
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn size(&self) -> (u32, u32) {
        self.src.dimensions()
    }

    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        if self.fit.as_ref().map(|f| f.0) != Some(area) {
            let (sw, sh) = self.src.dimensions();
            let (mw, mh) = (area.width as f64, area.height as f64 * 2.0);
            let scale = (mw / sw as f64).min(mh / sh as f64);
            let w = ((sw as f64 * scale) as u32).max(1);
            let h = ((sh as f64 * scale) as u32).max(1);
            self.fit = Some((area, image::imageops::resize(&self.src, w, h, FilterType::Triangle)));
        }
        let img = &self.fit.as_ref().unwrap().1;
        let (w, h) = img.dimensions();
        let ox = area.x + (area.width - w as u16) / 2;
        let oy = area.y + (area.height - h.div_ceil(2) as u16) / 2;
        let px = |x: u32, y: u32| -> Color {
            if y >= h {
                return Color::Reset;
            }
            let p = img.get_pixel(x, y).0;
            let a = p[3] as u32;
            let mix = |c: u8, b: u32| ((c as u32 * a + b * (255 - a)) / 255) as u8;
            Color::Rgb(mix(p[0], BG[0]), mix(p[1], BG[1]), mix(p[2], BG[2]))
        };
        for y in 0..h.div_ceil(2) {
            for x in 0..w {
                buf[(ox + x as u16, oy + y as u16)]
                    .set_symbol("▀")
                    .set_style(Style::default().fg(px(x, y * 2)).bg(px(x, y * 2 + 1)));
            }
        }
    }
}
