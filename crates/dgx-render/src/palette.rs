//! The 64x32 shading palette (step 2.5b), ported from `pallette` in `DX.c`.
//!
//! Rows run through 64 diffuse levels, columns through 32 specular levels.
//! Each row is a colour on a ramp between two colours; along the columns that
//! colour moves towards white (`Lit`), darkens (`Dark`) or stays (`Ramp`).
//! Every entry is scaled by 0.65.
//!
//! The arithmetic follows C, including its integer division along the ramp
//! and its truncations, so palettes match the C version exactly on an 8-bit
//! per channel display (`tests/replay.rs` compares the palettes in the
//! rasterizer dumps). On such a display the X server's nearest colour for a
//! 16-bit channel value is its high byte (C's `TrueColorChannel`).

use crate::canvas::{Rgb, rgb};
use crate::draw::PALETTE_LEN;

/// The colours DGraphX allocates by name (`AllocColors` in `Xfun.c`), as the
/// X11 colour database defines them.
pub mod named {
    use crate::canvas::{Rgb, rgb};

    /// "black"
    pub const BLACK: Rgb = rgb(0, 0, 0);
    /// "blue"
    pub const BLUE: Rgb = rgb(0, 0, 255);
    /// "green"
    pub const GREEN: Rgb = rgb(0, 255, 0);
    /// "cyan"
    pub const CYAN: Rgb = rgb(0, 255, 255);
    /// "red"
    pub const RED: Rgb = rgb(255, 0, 0);
    /// "magenta"
    pub const MAGENTA: Rgb = rgb(255, 0, 255);
    /// "brown"
    pub const BROWN: Rgb = rgb(165, 42, 42);
    /// "light gray"
    pub const LIGHT_GRAY: Rgb = rgb(211, 211, 211);
    /// "dark gray"
    pub const DARK_GRAY: Rgb = rgb(169, 169, 169);
    /// "light blue"
    pub const LIGHT_BLUE: Rgb = rgb(173, 216, 230);
    /// "light green"
    pub const LIGHT_GREEN: Rgb = rgb(144, 238, 144);
    /// "light cyan"
    pub const LIGHT_CYAN: Rgb = rgb(224, 255, 255);
    /// "yellow"
    pub const YELLOW: Rgb = rgb(255, 255, 0);
    /// "white"
    pub const WHITE: Rgb = rgb(255, 255, 255);
}

/// Diffuse levels: rows of the palette (`N_COLOR` in C).
pub const ROWS: usize = 64;

/// Specular levels: columns of the palette, the entries of a row
/// (`BW_COLOR` in C). Row `i`, column `j` is entry `i * COLUMNS + j`.
pub const COLUMNS: usize = 32;

/// How the specular levels change a row's colour (`modeColor` in C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 0: rows ramp from `first` to `second`; no specular change. Used for
    /// colour by height.
    Ramp,
    /// 1: rows ramp from black to `shading`; specular moves towards white.
    /// Used for lit surfaces.
    Lit,
    /// 2: rows ramp from `first` to `second`; specular darkens by up to 85%.
    Dark,
}

/// Everything a palette depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// How specular levels change colours.
    pub mode: Mode,
    /// Ramp start for `Ramp` and `Dark`.
    pub first: Rgb,
    /// Ramp end for `Ramp` and `Dark`.
    pub second: Rgb,
    /// Ramp end for `Lit` (`SetShadingColor` in C).
    pub shading: Rgb,
    /// Rows to fill, at most 64; the rest stay black (C leaves them stale,
    /// and nothing reads them).
    pub rows: usize,
}

/// A colour's channels as 16-bit X values (8-bit value x 257).
fn channels16(c: Rgb) -> [i32; 3] {
    [16, 8, 0].map(|s| ((c >> s) & 0xff) as i32 * 257)
}

/// Build the palette.
pub fn build(spec: &Spec) -> Box<[Rgb; PALETTE_LEN]> {
    let mut palette = Box::new([0; PALETTE_LEN]);
    let rows = spec.rows.min(ROWS);
    let (from, to) = match spec.mode {
        Mode::Lit => (named::BLACK, spec.shading),
        Mode::Ramp | Mode::Dark => (spec.first, spec.second),
    };
    let (f, s, w) = (channels16(from), channels16(to), channels16(named::WHITE));
    for i in 0..rows {
        // Integer arithmetic, as in C: unsigned short and int operands.
        let base = [0, 1, 2].map(|c| f64::from(f[c] + (s[c] - f[c]) * i as i32 / rows as i32));
        for j in 0..COLUMNS {
            let t = j as f64 / COLUMNS as f64;
            let channel = |c: usize| {
                let b = base[c];
                let k = match spec.mode {
                    Mode::Lit => (f64::from(w[c]) - b) * t,
                    Mode::Dark => -0.85 * b * t,
                    Mode::Ramp => 0.0,
                };
                // WGetColor takes unsigned int: truncate; then the high byte.
                ((0.65 * (b + k)) as u32 >> 8) as u8
            };
            palette[i * COLUMNS + j] = rgb(channel(0), channel(1), channel(2));
        }
    }
    palette
}

/// A palette rebuilt only when its [`Spec`] changes, as C caches it.
#[derive(Clone, Debug, Default)]
pub struct Cache {
    built: Option<(Spec, Box<[Rgb; PALETTE_LEN]>)>,
}

impl Cache {
    /// The palette for `spec`, rebuilding it only if `spec` changed.
    pub fn get(&mut self, spec: &Spec) -> &[Rgb; PALETTE_LEN] {
        if self.built.as_ref().is_none_or(|(s, _)| s != spec) {
            self.built = Some((*spec, build(spec)));
        }
        &self.built.as_ref().expect("just built").1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(mode: Mode) -> Spec {
        Spec {
            mode,
            first: named::BLUE,
            second: named::GREEN,
            shading: named::RED,
            rows: 64,
        }
    }

    #[test]
    fn lit_ramps_from_black_and_brightens_towards_white() {
        let p = build(&spec(Mode::Lit));
        assert_eq!(p[0], 0);
        // Last row, no specular: 0.65 x the shading colour's ramp end.
        let red = |c: Rgb| (c >> 16) & 0xff;
        assert!(red(p[63 * 32]) > 150 && p[63 * 32] & 0xffff == 0);
        // Specular adds white: green and blue rise along the row.
        assert!(p[63 * 32 + 31] & 0xff > p[63 * 32 + 1] & 0xff);
    }

    #[test]
    fn ramp_has_no_specular_change() {
        let p = build(&spec(Mode::Ramp));
        for i in 0..64 {
            assert!(
                p[i * 32..i * 32 + 32].iter().all(|&c| c == p[i * 32]),
                "row {i}"
            );
        }
        // 0.65 x 65535 = 42597, whose high byte is 166.
        assert_eq!(p[0], rgb(0, 0, 166));
    }

    #[test]
    fn dark_darkens() {
        let p = build(&spec(Mode::Dark));
        assert!(p[10 * 32 + 31] & 0xff < p[10 * 32] & 0xff);
    }

    #[test]
    fn short_palettes_leave_the_other_rows_black() {
        let p = build(&Spec {
            rows: 5,
            ..spec(Mode::Ramp)
        });
        assert_ne!(p[4 * 32], 0);
        assert!(p[5 * 32..].iter().all(|&c| c == 0));
    }

    #[test]
    fn cache_rebuilds_only_on_change() {
        let mut cache = Cache::default();
        let a = *cache.get(&spec(Mode::Lit));
        assert_eq!(*cache.get(&spec(Mode::Lit)), a);
        assert_ne!(*cache.get(&spec(Mode::Ramp)), a);
    }
}
