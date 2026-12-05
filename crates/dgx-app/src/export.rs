//! Saving a frame from the window (step 5.4): `e` writes the frame on screen
//! to a new numbered file, `dgraphx-0001.png`, `dgraphx-0002.png`, ..., in
//! the working directory. Without the `export` feature, which writes PNG,
//! the files are PPM.
//!
//! A file's number is one more than the highest of the files there, so files
//! sort in the order they were saved, across runs; one is never overwritten,
//! even by another `dgraphx` saving into the same directory at the same time.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

use dgx_render::Canvas;

/// What the file names start with.
pub const PREFIX: &str = "dgraphx-";

/// The extension of the files saved: `png`, or `ppm` without the `export`
/// feature.
pub const EXTENSION: &str = if cfg!(feature = "export") {
    "png"
} else {
    "ppm"
};

/// The name of file number `n`: [`PREFIX`], `n` in at least four digits,
/// then [`EXTENSION`].
pub fn name(n: u32) -> String {
    format!("{PREFIX}{n:04}.{EXTENSION}")
}

/// The number a saved file's name carries: [`PREFIX`], digits, then `.png`
/// or `.ppm`.
pub fn number(name: &OsStr) -> Option<u32> {
    let rest = name.to_str()?.strip_prefix(PREFIX)?;
    let digits = rest
        .strip_suffix(".png")
        .or_else(|| rest.strip_suffix(".ppm"))?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Write `canvas` to the next numbered file in `dir`, and return its path.
pub fn save(dir: &Path, canvas: &Canvas) -> io::Result<PathBuf> {
    let mut highest = 0;
    for entry in fs::read_dir(dir)? {
        if let Some(n) = number(&entry?.file_name()) {
            highest = highest.max(n);
        }
    }
    let mut n = highest;
    loop {
        n = n
            .checked_add(1)
            .ok_or_else(|| io::Error::other("no file number left"))?;
        let path = dir.join(name(n));
        // A new file only: another may have taken the number since.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                return match write(file, canvas) {
                    Ok(()) => Ok(path),
                    Err(err) => {
                        // Leave no partial file behind.
                        let _ = fs::remove_file(&path);
                        Err(err)
                    }
                };
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
}

/// Write `canvas` to `file` as [`EXTENSION`] says.
fn write(file: File, canvas: &Canvas) -> io::Result<()> {
    let mut out = BufWriter::new(file);
    #[cfg(feature = "export")]
    canvas.write_png(&mut out)?;
    #[cfg(not(feature = "export"))]
    canvas.write_ppm(&mut out)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_render::palette::named;

    /// A fresh directory, removed when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let pid = std::process::id();
            let dir = std::env::temp_dir().join(format!("dgraphx-export-{name}-{pid}"));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn canvas() -> Canvas {
        let mut canvas = Canvas::new(4, 3);
        canvas.clear(named::RED);
        canvas
    }

    #[test]
    fn names_and_numbers() {
        assert_eq!(name(1), format!("dgraphx-0001.{EXTENSION}"));
        assert_eq!(name(12345), format!("dgraphx-12345.{EXTENSION}"));
        for (name, n) in [
            ("dgraphx-0001.png", Some(1)),
            ("dgraphx-42.ppm", Some(42)),
            ("dgraphx-123456.png", Some(123_456)),
            ("dgraphx-.png", None),
            ("dgraphx-1.jpg", None),
            ("dgraphx-+1.png", None),
            ("dgraphx-1a.png", None),
            ("frame-0001.png", None),
            ("dgraphx-99999999999.png", None),
        ] {
            assert_eq!(number(OsStr::new(name)), n, "{name}");
        }
    }

    #[test]
    fn each_save_takes_the_next_number() {
        let dir = Dir::new("next");
        let dir = &dir.0;
        let first = save(dir, &canvas()).unwrap();
        assert_eq!(first, dir.join(name(1)));
        assert_eq!(save(dir, &canvas()).unwrap(), dir.join(name(2)));
        // After the highest, whatever the gaps and the other files.
        fs::write(dir.join("dgraphx-0007.ppm"), "").unwrap();
        fs::write(dir.join("dgraphx-0100.txt"), "").unwrap();
        fs::remove_file(&first).unwrap();
        assert_eq!(save(dir, &canvas()).unwrap(), dir.join(name(8)));
    }

    #[test]
    fn the_file_holds_the_frame() {
        let dir = Dir::new("frame");
        let path = save(&dir.0, &canvas()).unwrap();
        let mut expected = Vec::new();
        #[cfg(feature = "export")]
        canvas().write_png(&mut expected).unwrap();
        #[cfg(not(feature = "export"))]
        canvas().write_ppm(&mut expected).unwrap();
        assert_eq!(fs::read(path).unwrap(), expected);
    }

    #[test]
    fn errors_leave_nothing() {
        let dir = Dir::new("errors");
        let err = save(&dir.0.join("gone"), &canvas()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        fs::write(dir.0.join(format!("dgraphx-{}.png", u32::MAX)), "").unwrap();
        let err = save(&dir.0, &canvas()).unwrap_err();
        assert_eq!(err.to_string(), "no file number left");
    }
}
