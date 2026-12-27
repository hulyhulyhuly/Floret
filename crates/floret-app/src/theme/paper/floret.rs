//! "Floral stationery": warm, slightly desaturated paper tones with an ink-like
//! accent, so notes read like tinted notepaper rather than saturated UI chips.

use floret_core::model::{NoteColor, Rgb};

use super::{Paper, Stock};

pub(super) const STOCKS: [Stock; 2] = [
    // Warm ink on light paper.
    Stock {
        plain: Rgb::from_u32(0xffffff),
        ink: Rgb::from_u32(0x3b3326),
        shares: [0.15, 0.28, 0.45],
        far: Rgb::from_u32(0x000000),
        dot: 1.5,
        accent: 4.6,
    },
    // Warm parchment on dark paper.
    Stock {
        plain: Rgb::from_u32(0x1b1a1c),
        ink: Rgb::from_u32(0xede6da),
        shares: [0.15, 0.20, 0.33],
        far: Rgb::from_u32(0xffffff),
        dot: 2.0,
        accent: 6.0,
    },
];

/// The ready-made papers are drawn by hand.
pub(super) fn paper(color: NoteColor, dark: bool) -> Paper {
    // `[surface, header, border, dot, accent]`, in a light and in a dark window.
    let papers = match color {
        // Buttercup.
        NoteColor::Yellow => [
            [0xfff6d5, 0xfceaa8, 0xf0d77a, 0xf2b705, 0xa86b12],
            [0x3a3322, 0x4a4027, 0x5e512f, 0xe8b931, 0xf6cf63],
        ],
        // Sage leaf.
        NoteColor::Green => [
            [0xeef6e4, 0xdcedc8, 0xc2dca6, 0x7db46c, 0x4f7f3a],
            [0x263123, 0x2f3d2b, 0x3f5139, 0x8cc47a, 0xa9d99a],
        ],
        // Forget-me-not.
        NoteColor::Blue => [
            [0xe8f1fb, 0xd3e4f7, 0xb4cfee, 0x5b9bd5, 0x2f6dae],
            [0x212c38, 0x293747, 0x374a60, 0x6daee8, 0x9cc8f2],
        ],
        // Cherry blossom.
        NoteColor::Pink => [
            [0xfcebf0, 0xf8d6e1, 0xf0b9cb, 0xe87da0, 0xb4456b],
            [0x3a2730, 0x4a2f3b, 0x5f3c4c, 0xee8fb0, 0xf5b3ca],
        ],
        // Lavender.
        NoteColor::Purple => [
            [0xf1ecfa, 0xe2d8f5, 0xcdbdec, 0x9b7fd4, 0x6a4ca8],
            [0x2d2739, 0x382f48, 0x4a3e5f, 0xae95e6, 0xcdb9f5],
        ],
        // Pebble linen.
        NoteColor::Gray => [
            [0xf3f1ee, 0xe6e2dc, 0xd3cdc4, 0x9c958b, 0x625c54],
            [0x2a2826, 0x34312e, 0x45413c, 0xa8a198, 0xcfc8be],
        ],
        // Marigold.
        NoteColor::Orange => [
            [0xffefdd, 0xfdddb9, 0xf4c28e, 0xf0954a, 0x9c4f0d],
            [0x3b2d20, 0x4c3825, 0x62472d, 0xf0a35f, 0xf8c190],
        ],
        // Eucalyptus.
        NoteColor::Teal => [
            [0xe3f4f1, 0xc8e9e3, 0xa3d7ce, 0x45ac9e, 0x1d6e63],
            [0x1f302e, 0x263d3a, 0x33524d, 0x5cc2b3, 0x92dbd0],
        ],
        // Cornflower.
        NoteColor::Indigo => [
            [0xeaecfc, 0xd6daf9, 0xb9c0f1, 0x6272db, 0x4351b5],
            [0x25283d, 0x2d314d, 0x3c4267, 0x8390f0, 0xb1baf8],
        ],
        // Poppy.
        NoteColor::Red => [
            [0xfdeae7, 0xfad4ce, 0xf2b4ab, 0xe0604f, 0xae3628],
            [0x3c2624, 0x4d2e2a, 0x643a35, 0xec7b6b, 0xf6aba0],
        ],
        // Pressed oak leaf.
        NoteColor::Brown => [
            [0xf5ede4, 0xeadbca, 0xd8c1a8, 0xa5764a, 0x76502b],
            [0x30281f, 0x3e3226, 0x534331, 0xc0956a, 0xddbd9b],
        ],
        // Lily of the valley.
        NoteColor::White => [
            [0xffffff, 0xf6f5f3, 0xdfdcd7, 0xffffff, 0x57524b],
            [0x1e1d1c, 0x282725, 0x3f3c39, 0xf4f1ec, 0xdad5cd],
        ],
        NoteColor::Custom(color) => return STOCKS[usize::from(dark)].dyed(color),
    };
    Paper::drawn(papers[usize::from(dark)])
}
