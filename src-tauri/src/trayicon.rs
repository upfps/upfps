//! Иконка трея: логотип UpFPS (лаймовый квадрат с молнией) нужного размера.
//! Когда мышь пора заряжать — жёлтая точка в углу; сам заряд — в подсказке и попапе.

use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

const ACCENT: [u8; 3] = [0xB8, 0xF3, 0x4A];
const WARN: [u8; 3] = [0xFF, 0xB5, 0x47];
const INK: [u8; 3] = [0x0E, 0x10, 0x13];

/// Размер маленькой иконки для текущего масштаба экрана (16 при 100%, 24 при 150%).
fn icon_size() -> u32 {
    (unsafe { GetSystemMetrics(SM_CXSMICON) }).clamp(16, 64) as u32
}

/// Точка внутри многоугольника (чёт-нечет).
fn in_polygon(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Логотип UpFPS для трея: лаймовый квадрат с молнией, как `assets/app-icon.svg`.
/// `alert` — жёлтая точка в углу: мышь пора заряжать.
pub fn logo_icon(alert: bool) -> (Vec<u8>, u32) {
    let size = icon_size();
    let s = size as f32;
    let k = s / 24.0;
    // Молния из логотипа: path «M13 2 4 14h7l-1 8 9-12h-7z». В трее 16 px, поэтому крупнее, чем на
    // большой иконке (0.82 вместо 0.65), — иначе молния превращается в крестик.
    let m = 0.82;
    let bolt: Vec<(f32, f32)> = [
        (13.0, 2.0),
        (4.0, 14.0),
        (11.0, 14.0),
        (10.0, 22.0),
        (19.0, 10.0),
        (12.0, 10.0),
    ]
    .iter()
    .map(|&(x, y)| ((12.0 - 11.5 * m + m * x) * k, (12.0 - 12.0 * m + m * y) * k))
    .collect();
    let radius = 6.0 * k;
    let (dot_c, dot_r, ring) = (s * 0.8, s * 0.17, s * 0.07);

    const N: u32 = 4;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0f32; 3];
            let mut alpha = 0f32;
            for sy in 0..N {
                for sx in 0..N {
                    let px = x as f32 + (sx as f32 + 0.5) / N as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / N as f32;
                    let d = ((px - dot_c).powi(2) + (py - dot_c).powi(2)).sqrt();
                    let color = if alert && d <= dot_r {
                        Some(WARN)
                    } else if alert && d <= dot_r + ring {
                        Some(INK)
                    } else {
                        let cx = px.clamp(radius, s - radius);
                        let cy = py.clamp(radius, s - radius);
                        let in_rect = (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius;
                        in_rect.then(|| {
                            if in_polygon(px, py, &bolt) {
                                INK
                            } else {
                                ACCENT
                            }
                        })
                    };
                    if let Some(c) = color {
                        for i in 0..3 {
                            acc[i] += c[i] as f32;
                        }
                        alpha += 1.0;
                    }
                }
            }
            if alpha > 0.0 {
                let i = ((y * size + x) * 4) as usize;
                for c in 0..3 {
                    rgba[i + c] = (acc[c] / alpha).round() as u8;
                }
                rgba[i + 3] = (alpha / (N * N) as f32 * 255.0).round() as u8;
            }
        }
    }
    (rgba, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_has_bolt_corners_and_alert_dot() {
        let (rgba, size) = logo_icon(false);
        assert_eq!(rgba.len(), (size * size * 4) as usize);
        let px = |x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        // Угол прозрачный (скруглён), центр — тёмная молния, край у середины — лайм.
        assert_eq!(px(0, 0)[3], 0);
        assert!(
            px(size / 2, size / 2)[1] < 0x60,
            "центр {:?}",
            px(size / 2, size / 2)
        );
        assert_eq!(px(1, size / 2), [ACCENT[0], ACCENT[1], ACCENT[2], 255]);
        // С предупреждением в правом нижнем углу жёлтая точка.
        let (alert, _) = logo_icon(true);
        let c = ((size * 80 / 100) * size + size * 80 / 100) as usize * 4;
        assert_eq!(&alert[c..c + 3], &WARN);
    }

    /// Картинка для глаз: `cargo test dump_icon -- --ignored`, потом открыть RAW как RGBA.
    #[test]
    #[ignore]
    fn dump_icon() {
        for alert in [false, true] {
            let (rgba, size) = logo_icon(alert);
            let path = std::env::temp_dir().join(format!("upfps-logo-{alert}.raw"));
            std::fs::write(&path, &rgba).unwrap();
            eprintln!("{} {size}x{size}", path.display());
        }
    }
}
