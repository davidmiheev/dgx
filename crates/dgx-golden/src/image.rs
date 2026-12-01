//! Whole-frame image comparison with tolerance (step 2.7).
//!
//! Frames that include text cannot match bit for bit: glyphs depend on the X
//! server's fonts. Two images pass when at most a given fraction of pixels
//! outside the masks differ by more than a given number of levels in any
//! channel (by default 1% and 8 levels, as `tests/golden/README.md` says).

use crate::fb::FormatError;

/// An RGB image, `0x00RRGGBB` per pixel, row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Pixels, row-major.
    pub pixels: Vec<u32>,
}

/// A rectangle of pixels, `[x, x + w) x [y, y + h)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    /// Left column.
    pub x: usize,
    /// Top row.
    pub y: usize,
    /// Width.
    pub w: usize,
    /// Height.
    pub h: usize,
}

impl Rect {
    fn contains(&self, x: usize, y: usize) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// The run-time label of 3D variants 6 and 7, which changes from run to run
/// (`time:` at rows 71-79, columns 86-96), with a margin.
pub const SOLVER_TIME_LABEL: Rect = Rect {
    x: 80,
    y: 66,
    w: 48,
    h: 18,
};

/// How close two images must be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// A pixel differs when a channel differs by more than this.
    pub levels: u8,
    /// At most this fraction of the compared pixels may differ.
    pub max_fraction: f64,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            levels: 8,
            max_fraction: 0.01,
        }
    }
}

/// The result of comparing two images.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// Pixels compared (outside the masks).
    pub compared: usize,
    /// Pixels differing by more than the tolerance's levels.
    pub differing: usize,
    /// Largest channel difference seen, over all compared pixels.
    pub max_delta: u8,
    /// Bounding box of the differing pixels.
    pub bbox: Option<Rect>,
    tolerance: Tolerance,
}

impl Comparison {
    /// Fraction of compared pixels that differ.
    pub fn fraction(&self) -> f64 {
        if self.compared == 0 {
            0.0
        } else {
            self.differing as f64 / self.compared as f64
        }
    }

    /// Whether the images are close enough.
    pub fn passes(&self) -> bool {
        self.fraction() <= self.tolerance.max_fraction
    }
}

/// Compare `a` and `b` outside `masks`.
///
/// # Panics
///
/// If the images have different sizes.
pub fn compare(a: &Image, b: &Image, masks: &[Rect], tolerance: Tolerance) -> Comparison {
    assert_eq!(
        (a.width, a.height),
        (b.width, b.height),
        "image sizes differ"
    );
    let (mut compared, mut differing, mut max_delta) = (0, 0, 0u8);
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..a.height {
        for x in 0..a.width {
            if masks.iter().any(|m| m.contains(x, y)) {
                continue;
            }
            compared += 1;
            let (p, q) = (a.pixels[y * a.width + x], b.pixels[y * a.width + x]);
            let delta = [16, 8, 0]
                .map(|s| ((p >> s) & 0xff).abs_diff((q >> s) & 0xff) as u8)
                .into_iter()
                .max()
                .unwrap();
            max_delta = max_delta.max(delta);
            if delta > tolerance.levels {
                differing += 1;
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    let bbox = (differing > 0).then(|| Rect {
        x: x0,
        y: y0,
        w: x1 - x0 + 1,
        h: y1 - y0 + 1,
    });
    Comparison {
        compared,
        differing,
        max_delta,
        bbox,
        tolerance,
    }
}

/// Parse a binary PPM (P6, maxval 255).
pub fn parse_ppm(bytes: &[u8]) -> Result<Image, FormatError> {
    let bad = || FormatError("not a binary PPM with maxval 255".into());
    let mut fields = Vec::new();
    let mut pos = 2;
    if !bytes.starts_with(b"P6") {
        return Err(bad());
    }
    while fields.len() < 3 {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        let text = std::str::from_utf8(&bytes[start..pos]).map_err(|_| bad())?;
        fields.push(text.parse::<usize>().map_err(|_| bad())?);
    }
    let [width, height, maxval] = fields[..] else {
        return Err(bad());
    };
    // Exactly one whitespace byte ends the header.
    let data = bytes.get(pos + 1..).ok_or_else(bad)?;
    if maxval != 255 || data.len() != 3 * width * height {
        return Err(bad());
    }
    let pixels = data
        .chunks_exact(3)
        .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
        .collect();
    Ok(Image {
        width,
        height,
        pixels,
    })
}

/// Load `images/<scene>.ppm`, the C window image, or `None` if the images
/// were not generated (`scripts/sync-goldens.sh` makes them).
///
/// # Panics
///
/// If the file exists but is malformed: this is a test helper.
pub fn load(scene: &str) -> Option<Image> {
    let bytes = std::fs::read(crate::dir().join("images").join(format!("{scene}.ppm"))).ok()?;
    Some(parse_ppm(&bytes).unwrap_or_else(|e| panic!("{scene}.ppm: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: Vec<u32>) -> Image {
        Image {
            width: 4,
            height: 2,
            pixels,
        }
    }

    #[test]
    fn identical_images_pass() {
        let a = image(vec![0x10_2030; 8]);
        let c = compare(&a, &a, &[], Tolerance::default());
        assert_eq!(
            (c.compared, c.differing, c.max_delta, c.bbox),
            (8, 0, 0, None)
        );
        assert!(c.passes());
    }

    #[test]
    fn small_differences_are_within_the_levels() {
        let a = image(vec![0x80_8080; 8]);
        let mut b = a.clone();
        b.pixels[3] = 0x88_8080; // 8 levels: within
        b.pixels[6] = 0x80_8089; // 9 levels: differs
        let c = compare(&a, &b, &[], Tolerance::default());
        assert_eq!((c.differing, c.max_delta), (1, 9));
        assert_eq!(
            c.bbox,
            Some(Rect {
                x: 2,
                y: 1,
                w: 1,
                h: 1
            })
        );
        assert!(!c.passes(), "1 of 8 pixels is more than 1%");
        let loose = Tolerance {
            levels: 8,
            max_fraction: 0.2,
        };
        assert!(compare(&a, &b, &[], loose).passes());
    }

    #[test]
    fn masks_hide_pixels() {
        let a = image(vec![0; 8]);
        let mut b = a.clone();
        b.pixels[5] = 0xff_ffff;
        let mask = Rect {
            x: 1,
            y: 1,
            w: 1,
            h: 1,
        };
        let c = compare(&a, &b, &[mask], Tolerance::default());
        assert_eq!((c.compared, c.differing), (7, 0));
    }

    #[test]
    fn reads_ppm_with_any_header_spacing() {
        let img = parse_ppm(b"P6 2\n1  255\n\x01\x02\x03\xff\x00\x10").unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(img.pixels, [0x01_0203, 0xff_0010]);
        assert!(parse_ppm(b"P6\n2 1\n65535\n").is_err());
        assert!(parse_ppm(b"P5\n1 1\n255\n\x00").is_err());
        assert!(parse_ppm(b"P6\n2 1\n255\n\x00").is_err());
    }
}
