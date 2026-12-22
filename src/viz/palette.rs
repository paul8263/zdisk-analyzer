use gpui::Rgba;

const PALETTE: [u32; 12] = [
    0x4E79A7, 0xF28E2B, 0xE15759, 0x76B7B2, 0x59A14F, 0xEDC948, 0xB07AA1, 0xFF9DA7, 0x9C755F,
    0xBAB0AC, 0x86BCB6, 0xD372E8,
];

pub fn base_color(index: usize) -> Rgba {
    let hex = PALETTE[index % PALETTE.len()];
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

/// Siblings under the focused node get distinct palette colors; deeper levels
/// inherit the ancestor's hue with alternating lightness.
pub fn color_for(top_index: usize, depth: u32) -> Rgba {
    let base = base_color(top_index);
    match depth % 4 {
        2 => shade(base, 1.14),
        3 => shade(base, 0.84),
        _ => base,
    }
}

pub fn hover_color(c: Rgba) -> Rgba {
    Rgba {
        r: (c.r + 0.22).min(1.0),
        g: (c.g + 0.22).min(1.0),
        b: (c.b + 0.22).min(1.0),
        a: 1.0,
    }
}

pub fn darken(c: Rgba, factor: f32) -> Rgba {
    shade(c, factor)
}

fn shade(c: Rgba, factor: f32) -> Rgba {
    if factor >= 1.0 {
        let t = (factor - 1.0).clamp(0.0, 1.0);
        Rgba {
            r: c.r + (1.0 - c.r) * t,
            g: c.g + (1.0 - c.g) * t,
            b: c.b + (1.0 - c.b) * t,
            a: 1.0,
        }
    } else {
        Rgba {
            r: c.r * factor,
            g: c.g * factor,
            b: c.b * factor,
            a: 1.0,
        }
    }
}
