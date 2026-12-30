//! Composition de l'overlay FPS : fond arrondi translucide + texte, en alpha prémultiplié.
//! Les pixels sont au format 0xAARRGGBB (BGRA en mémoire), celui qu'attend Windows.

pub struct Look {
    pub background: u32,
    pub border: u32,
    /// 0 = fond opaque, 10 = fond invisible.
    pub transparency: u8,
    pub radius: f32,
    /// Vrai : un fond invisible reste saisissable à la souris (alpha 1/255).
    pub grabbable: bool,
}

fn channels(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((c >> s) & 255) as f32)
}

/// Part du pixel située à l'intérieur du rectangle arrondi (lissée).
fn inside(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let dx = (r - x).max(x - (w - r)).max(0.0);
    let dy = (r - y).max(y - (h - r)).max(0.0);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// `mask` : texte dessiné en blanc sur noir (couverture). `color` : le même texte en couleur sur noir.
pub fn compose(width: usize, height: usize, mask: &[u32], color: &[u32], look: &Look) -> Vec<u32> {
    let alpha = 1.0 - f32::from(look.transparency.min(10)) / 10.0;
    let (bg, border) = (channels(look.background), channels(look.border));
    let (w, h) = (width as f32, height as f32);
    let cover = |i: usize| (mask[i] & 255) as f32 / 255.0;
    let mut out = vec![0u32; width * height];
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let shape = inside(px, py, w, h, look.radius);
            let inner = inside(px - 1.0, py - 1.0, w - 2.0, h - 2.0, (look.radius - 1.0).max(0.0));
            let edge = (shape - inner).clamp(0.0, 1.0);
            let base_a = (shape - edge) * alpha;
            let edge_a = edge * alpha * 0.7;
            let mut a = base_a + edge_a;
            let mut rgb = [0, 1, 2].map(|c| bg[c] * base_a + border[c] * edge_a);
            // Ombre portée : garde le texte lisible quand le fond s'efface.
            if x > 0 && y > 0 {
                let shadow = cover(i - width - 1) * (1.0 - alpha) * 0.8;
                rgb = rgb.map(|v| v * (1.0 - shadow));
                a = shadow + a * (1.0 - shadow);
            }
            let t = cover(i);
            let text = channels(color[i]);
            rgb = [0, 1, 2].map(|c| text[c] + rgb[c] * (1.0 - t));
            a = t + a * (1.0 - t);
            if look.grabbable && shape > 0.5 {
                a = a.max(1.0 / 255.0);
            }
            let a8 = (a * 255.0).round().min(255.0);
            let [r, g, b] = rgb.map(|v| v.round().min(a8) as u32);
            out[i] = ((a8 as u32) << 24) | (r << 16) | (g << 8) | b;
        }
    }
    out
}
