//! 托盘只在显示内容改变时重绘，图标和文本独立更新。
use crate::sampler::Sample;
use std::time::{Duration, Instant};
use tauri::{AppHandle, image::Image};

fn color(pct: u8) -> [u8; 3] {
    match pct {
        0..50 => [60, 219, 151],
        50..80 => [255, 174, 64],
        _ => [255, 89, 97],
    }
}

fn pixels(cpu: u8, mem: u8) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            // 圆角矩形有符号距离。外沿与内侧边框各用一个像素做覆盖率过渡。
            let edge = |i: i32| ((i as f32 - 15.5).abs() - 9.).max(0.);
            let d = edge(x).hypot(edge(y)) - 7.;
            let alpha = (0.5 - d).clamp(0., 1.);
            let border = (1.5 + d).clamp(0., 1.);
            let mut rgb = [23., 29., 38.].map(|v| (v + border * 52.) as u8);
            let pct = match x {
                6..14 => Some(cpu),
                18..26 => Some(mem),
                _ => None,
            };
            if let Some(v) = pct
                && (5..27).contains(&y)
            {
                let fill = (y as f32 + 1. - (27. - 22. * v as f32 / 100.)).clamp(0., 1.);
                rgb = color(v).map(|c| (52. + (c as f32 - 52.) * fill) as u8);
            }
            rgba.extend(rgb);
            rgba.push((alpha * 255.).round() as u8);
        }
    }
    rgba
}

fn rate(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["K", "M", "G", "T"] {
        if value < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    if value < 10. && unit != "B" {
        format!("{value:.1}{unit}")
    } else {
        format!("{value:.0}{unit}")
    }
}

#[derive(Default)]
pub struct TrayUpdater {
    last: Option<Instant>,
    icon: Option<(u8, u8)>,
    tooltip: String,
}
impl TrayUpdater {
    pub fn update(&mut self, app: &AppHandle, s: &Sample, dynamic: bool) {
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.last = Some(Instant::now());
        let Some(tray) = app.tray_by_id("main-tray") else {
            return;
        };
        let cpu = s.cpu_total.round().clamp(0., 100.) as u8;
        let mem = s.mem_pct().round().clamp(0., 100.) as u8;
        let icon = dynamic.then_some((cpu, mem));
        if self.icon != icon {
            let image = if dynamic {
                Some(Image::new_owned(pixels(cpu, mem), 32, 32))
            } else {
                app.default_window_icon().cloned()
            };
            if tray.set_icon(image).is_ok() {
                self.icon = icon;
            }
        }
        let (rx, tx) = s.net();
        let gpu = s
            .gpu
            .as_ref()
            .map(|g| format!(" · GPU {}%", g.util))
            .unwrap_or_default();
        let text = format!(
            "Pulse · CPU {cpu}% · MEM {mem}%{gpu} · ↓{} ↑{}",
            rate(rx),
            rate(tx)
        );
        if self.tooltip != text && tray.set_tooltip(Some(&text)).is_ok() {
            self.tooltip = text;
        }
    }
}

#[test]
fn tray_pixels() {
    let buf = pixels(49, 80);
    assert_eq!(buf.len(), 4096);
    let pixel = |x: usize, y: usize| &buf[(y * 32 + x) * 4..(y * 32 + x + 1) * 4];
    assert_eq!(pixel(0, 0)[3], 0);
    assert_eq!(pixel(8, 23)[..3], color(49));
    assert_eq!(pixel(20, 23)[..3], color(80));
    assert_ne!(pixel(8, 6)[..3], color(49));
    assert!(
        buf.as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0 && p[3] < 255)
    );
    assert_ne!(color(49), color(50));
    assert_eq!(rate(80 * 1024), "80K");
}
