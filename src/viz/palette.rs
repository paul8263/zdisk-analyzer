use gpui::Rgba;

const PALETTE: [u32; 24] = [
    0x4E79A7, 0xF28E2B, 0xE15759, 0x76B7B2, 0x59A14F, 0xEDC948, 0xB07AA1, 0xFF9DA7, 0x9C755F,
    0xBAB0AC, 0x86BCB6, 0xD372E8, 0xA6CEE3, 0xFDB462, 0x8CD17D, 0xFB8072, 0xFFFFB3, 0xBEBADA,
    0x80B1D3, 0xFCCDE5, 0xB3DE69, 0xCAB2D6, 0x8DD3C7, 0xFFED6F,
];

/// Palette step between siblings; coprime with the palette size so up to 24
/// siblings all get different, well-separated colors.
const SIBLING_STEP: usize = 11;

/// Pick a palette slot for the `index`-th sibling at this level. Top-level
/// siblings use palette order; deeper levels derive their slot from the
/// parent's so every branch has its own colors and no tile inherits the
/// parent's hue.
pub fn sibling_color_index(parent_color_index: Option<usize>, index: usize) -> usize {
    let len = PALETTE.len();
    match parent_color_index {
        None => index % len,
        Some(parent_index) => (parent_index + 1 + index * SIBLING_STEP) % len,
    }
}

pub fn base_color(index: usize) -> Rgba {
    let hex = PALETTE[index % PALETTE.len()];
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

/// Color for a sibling; `index` is the sibling's palette slot (already offset
/// per level by the layout), and `depth` adds a slight lightness variation so
/// parent and child tiles stay distinguishable.
pub fn color_for(index: usize, depth: u32) -> Rgba {
    let base = base_color(index);
    match depth % 4 {
        2 => shade(base, 1.10),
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
