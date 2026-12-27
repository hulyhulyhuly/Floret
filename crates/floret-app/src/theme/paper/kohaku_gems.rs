//! Papers of warm stone, each washed with one gem. A gem has a mark, for dots and
//! lines, and an ink, for words.

use floret_core::model::{NoteColor, Rgb};

use super::{Paper, Stock};

pub(super) const STOCKS: [Stock; 2] = [
    Stock {
        plain: Rgb::from_u32(0xffffff),
        ink: Rgb::from_u32(0x24211d),
        shares: [0.11, 0.20, 0.42],
        far: Rgb::from_u32(0x000000),
        dot: 1.5,
        accent: 4.6,
    },
    Stock {
        plain: Rgb::from_u32(0x2a2724),
        ink: Rgb::from_u32(0xf3efe9),
        shares: [0.13, 0.22, 0.42],
        far: Rgb::from_u32(0xffffff),
        dot: 1.5,
        accent: 4.6,
    },
];

/// There are seven gems. The colors between them are mixed from two, or are the
/// shadow of one.
pub(super) fn paper(color: NoteColor, dark: bool) -> Paper {
    let stock = &STOCKS[usize::from(dark)];
    // `[mark, ink]`, in a light and in a dark window.
    let gem = match color {
        // Amber.
        NoteColor::Yellow => [[0xd4920a, 0x7c5300], [0xd4920a, 0xf0cf8c]],
        // Sage.
        NoteColor::Green => [[0x5a9e6f, 0x3a6b48], [0x5a9e6f, 0xa8d5b5]],
        // Sapphire.
        NoteColor::Blue => [[0x0f52ba, 0x0f52ba], [0x6f9be6, 0xb5cdf5]],
        // Coral and taaffeite.
        NoteColor::Pink => [[0xc27593, 0x8a4460], [0xc27593, 0xebbacb]],
        // Taaffeite.
        NoteColor::Purple => [[0xa57eae, 0x6b4670], [0xa57eae, 0xe8d5ed]],
        // The stone itself.
        NoteColor::Gray => [[0xa09a92, 0x4a4540], [0xa09a92, 0xd6d0c8]],
        // Amber and coral.
        NoteColor::Orange => [[0xd67f3f, 0x8a4a1c], [0xd67f3f, 0xf0be95]],
        // Aquamarine.
        NoteColor::Teal => [[0x4c9989, 0x1b6b5a], [0x4c9989, 0xa9d8cd]],
        // Iolite.
        NoteColor::Indigo => [[0x5a4fcf, 0x5a4fcf], [0x9d94f0, 0xddd0f0]],
        // Coral.
        NoteColor::Red => [[0xd46b6b, 0xa94646], [0xd46b6b, 0xeba9a9]],
        // Amber in the shade.
        NoteColor::Brown => [[0x8b5e00, 0x6a4700], [0xa8782e, 0xddc08e]],
        // Bare stone.
        NoteColor::White => {
            // `[surface, header, border, dot, accent]`.
            let bare = [
                [0xffffff, 0xf2eee8, 0xcdc5ba, 0xffffff, 0x4a4540],
                [0x2a2724, 0x35312d, 0x4a4540, 0xf3efe9, 0xd6d0c8],
            ];
            return Paper::drawn(bare[usize::from(dark)]);
        }
        NoteColor::Custom(color) => return stock.dyed(color),
    };
    let [mark, ink] = gem[usize::from(dark)].map(Rgb::from_u32);
    Paper {
        dot: mark,
        accent: ink,
        ..stock.dyed(mark)
    }
}
