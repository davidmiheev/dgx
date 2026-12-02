//! Colour and depth buffers.

use std::io::{self, Write};

/// A colour as `0x00RRGGBB`.
pub type Rgb = u32;

/// Pack 8-bit channels into an [`Rgb`].
pub const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

/// A frame: one colour and one depth value per pixel, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    width: usize,
    height: usize,
    color: Vec<Rgb>,
    depth: Vec<f32>,
}

/// A run of whole rows of a [`Canvas`], borrowed mutably.
///
/// Bands never overlap, so each one can go to a different thread: this is how
/// the port replaces the row-index arithmetic of the C rasterizer threads.
#[derive(Debug)]
pub struct Band<'a> {
    /// Index of the band's first row in the canvas.
    pub y0: usize,
    /// Width of the canvas, and of every row.
    pub width: usize,
    /// Colour of the band's rows.
    pub color: &'a mut [Rgb],
    /// Depth of the band's rows.
    pub depth: &'a mut [f32],
}

impl Canvas {
    /// A black canvas with every pixel infinitely far away.
    pub fn new(width: usize, height: usize) -> Self {
        let n = width * height;
        Self {
            width,
            height,
            color: vec![0; n],
            depth: vec![0.0; n],
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Fill with `background` and reset depth (`FB_Begin` in C).
    pub fn clear(&mut self, background: Rgb) {
        self.color.fill(background);
        self.depth.fill(0.0);
    }

    /// Colour buffer, row-major.
    pub fn color(&self) -> &[Rgb] {
        &self.color
    }

    /// Depth buffer (`1/w`, larger is nearer), row-major.
    pub fn depth(&self) -> &[f32] {
        &self.depth
    }

    /// Set the colour of pixel `(x, y)`, if it is on the canvas; depth is
    /// left alone.
    pub(crate) fn put(&mut self, x: i64, y: i64, colour: Rgb) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            self.color[y as usize * self.width + x as usize] = colour;
        }
    }

    /// Split into bands of `rows` rows (the last band may be shorter).
    ///
    /// # Panics
    ///
    /// If `rows` is 0.
    pub fn bands(&mut self, rows: usize) -> impl Iterator<Item = Band<'_>> {
        assert!(rows > 0, "a band needs at least one row");
        let chunk = (self.width * rows).max(1);
        let width = self.width;
        self.color
            .chunks_mut(chunk)
            .zip(self.depth.chunks_mut(chunk))
            .enumerate()
            .map(move |(i, (color, depth))| Band {
                y0: i * rows,
                width,
                color,
                depth,
            })
    }

    /// Write the colour buffer as a binary PPM (P6) image.
    pub fn write_ppm(&self, mut out: impl Write) -> io::Result<()> {
        write!(out, "P6\n{} {}\n255\n", self.width, self.height)?;
        let bytes: Vec<u8> = self
            .color
            .iter()
            .flat_map(|&c| [(c >> 16) as u8, (c >> 8) as u8, c as u8])
            .collect();
        out.write_all(&bytes)
    }

    /// Write the colour buffer as an 8-bit RGB PNG (feature `export`).
    #[cfg(feature = "export")]
    pub fn write_png(&self, out: impl Write) -> io::Result<()> {
        let size = |n: usize| u32::try_from(n).map_err(io::Error::other);
        let mut encoder = png::Encoder::new(out, size(self.width)?, size(self.height)?);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = self
            .color
            .iter()
            .flat_map(|&c| [(c >> 16) as u8, (c >> 8) as u8, c as u8])
            .collect();
        let mut writer = encoder.write_header().map_err(io::Error::other)?;
        writer.write_image_data(&bytes).map_err(io::Error::other)?;
        writer.finish().map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_packs_channels() {
        assert_eq!(rgb(0x12, 0x34, 0x56), 0x0012_3456);
    }

    #[test]
    fn clear_sets_colour_and_far_depth() {
        let mut canvas = Canvas::new(3, 2);
        canvas.depth[4] = 0.5;
        canvas.clear(rgb(1, 2, 3));
        assert!(canvas.color().iter().all(|&c| c == rgb(1, 2, 3)));
        assert!(canvas.depth().iter().all(|&z| z == 0.0));
    }

    #[test]
    fn bands_cover_every_row_once() {
        let mut canvas = Canvas::new(5, 70);
        let width = canvas.width();
        let mut next_row = 0;
        for band in canvas.bands(32) {
            assert_eq!(band.y0, next_row);
            assert_eq!(band.color.len(), band.depth.len());
            assert_eq!(band.color.len() % width, 0);
            band.color.fill(band.y0 as Rgb);
            next_row += band.color.len() / width;
        }
        assert_eq!(next_row, 70);
        // Rows 64..70 form the short last band.
        assert_eq!(canvas.color()[69 * width], 64);
    }

    #[test]
    fn empty_canvas_has_no_bands() {
        assert_eq!(Canvas::new(0, 10).bands(32).count(), 0);
        assert_eq!(Canvas::new(10, 0).bands(32).count(), 0);
    }

    #[cfg(feature = "export")]
    #[test]
    fn png_round_trips() {
        let mut canvas = Canvas::new(3, 2);
        canvas.clear(rgb(1, 2, 3));
        canvas.color[4] = rgb(0xfe, 0x80, 0x00);
        let mut out = Vec::new();
        canvas.write_png(&mut out).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(out))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(
            (info.width, info.height, info.color_type),
            (3, 2, png::ColorType::Rgb)
        );
        let pixels: Vec<Rgb> = buf[..info.buffer_size()]
            .chunks_exact(3)
            .map(|p| rgb(p[0], p[1], p[2]))
            .collect();
        assert_eq!(pixels, canvas.color());
    }

    #[test]
    fn ppm_has_header_and_rgb_bytes() {
        let mut canvas = Canvas::new(2, 1);
        canvas.clear(rgb(0xaa, 0xbb, 0xcc));
        let mut out = Vec::new();
        canvas.write_ppm(&mut out).unwrap();
        let header = b"P6\n2 1\n255\n";
        assert_eq!(&out[..header.len()], header);
        assert_eq!(&out[header.len()..], [0xaa, 0xbb, 0xcc, 0xaa, 0xbb, 0xcc]);
    }
}
