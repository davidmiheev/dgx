//! The 2D view, ported from `DX.c` (`SetSize`, `scale`, `xshift`, `yshift`,
//! and the level of `DrawGrid`'s lines).
//!
//! The view is the window onto the plane, `[xmin, xmax] x [ymin, ymax]`, and
//! its scale in plane units per pixel. The arithmetic follows C operation for
//! operation, so a sequence of pans and zooms ends on the same window as C's,
//! bit for bit (`dgx-app/tests/golden_state.rs`).
//!
//! The grid lines are a power of two apart: one unit at [`Plane::level`] 0,
//! half as far at level 1. The level follows the view a step at a time, as C
//! draws a frame ([`Plane::follow_grid`]): from the window the level last
//! changed at (or the view was fitted to the window), a view more than twice
//! as wide or high takes it down a step, one less than half as wide or high
//! up a step.

/// Plane units per pixel of a fresh view (`INIT_SCALE` in C).
pub const INITIAL_SCALE: f64 = 0.01;

/// The 2D view: what part of the plane a window of `width` x `height` pixels
/// shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Plane {
    width: f64,
    height: f64,
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
    xc: f64,
    yc: f64,
    /// `key_1` in `DX.c`: grid lines are `2^-level` units apart.
    level: i32,
    /// The window when the level last changed, or the view was fitted to
    /// the window (`gridleft`, `gridright`, `griddown`, `gridup`).
    grid: [f64; 4],
}

impl Plane {
    /// A fresh view of a window of `width` x `height` pixels: the origin in
    /// the middle, [`INITIAL_SCALE`] units per pixel (C, on `Ctrl`).
    pub fn new(width: f64, height: f64) -> Self {
        let mut plane = Self {
            width,
            height,
            xmin: 0.0,
            xmax: 0.0,
            ymin: 0.0,
            ymax: 0.0,
            xc: INITIAL_SCALE,
            yc: INITIAL_SCALE,
            level: 0,
            grid: [0.0; 4],
        };
        plane.resize(width, height);
        plane
    }

    /// A fresh view centred on `(x, 0)`: [`Plane::new`] moved sideways, the
    /// same view when `x` is 0.
    pub fn centred(width: f64, height: f64, x: f64) -> Self {
        let mut plane = Self::new(width, height);
        plane.xmin = x;
        plane.xmax = x;
        plane.resize(width, height);
        plane
    }

    /// A view as C's state has it: the window `[xmin, xmax, ymin, ymax]`,
    /// the scale `[xc, yc]`, the grid level and the window it was set at
    /// (`[gridleft, gridright, griddown, gridup]`), for a window of `width` x
    /// `height` pixels.
    pub fn from_parts(
        (width, height): (f64, f64),
        window: [f64; 4],
        [xc, yc]: [f64; 2],
        level: i32,
        grid: [f64; 4],
    ) -> Self {
        let [xmin, xmax, ymin, ymax] = window;
        Self {
            width,
            height,
            xmin,
            xmax,
            ymin,
            ymax,
            xc,
            yc,
            level,
            grid,
        }
    }

    /// Fit the view to a window of `width` x `height` pixels: the same centre
    /// and scale, so the plane keeps its size on screen (`SetSize`). The grid
    /// keeps its level, and starts following the view from here.
    pub fn resize(&mut self, width: f64, height: f64) {
        self.width = width;
        self.height = height;
        let xcent = (self.xmax + self.xmin) / 2.0;
        let ycent = (self.ymax + self.ymin) / 2.0;
        self.xmin = xcent - width * self.xc / 2.0;
        self.xmax = xcent + width * self.xc / 2.0;
        self.ymin = ycent - height * self.yc / 2.0;
        self.ymax = ycent + height * self.yc / 2.0;
        self.grid = self.window();
    }

    /// Move the grid level a step towards the view, as C does when it draws
    /// a 2D frame (`DrawGrid`): up a step (finer) if the view is less than
    /// half as wide or high as the window the level was set at, down a step
    /// if it is more than twice as wide or high (both, so no change, if it
    /// is both). If it moved, the level is then set at this view.
    pub fn follow_grid(&mut self) {
        let [left, right, down, up] = self.grid;
        let (w, h) = (self.xmax - self.xmin, self.ymax - self.ymin);
        let mut changed = false;
        if right - left > 2.0 * w || up - down > 2.0 * h {
            self.level += 1;
            changed = true;
        }
        if right - left < w / 2.0 || up - down < h / 2.0 {
            self.level -= 1;
            changed = true;
        }
        if changed {
            self.grid = self.window();
        }
    }

    /// The grid level: lines are `2^-level` units apart (`key_1` in `DX.c`).
    pub fn level(&self) -> i32 {
        self.level
    }

    /// The window the grid level was set at: `[left, right, down, up]`.
    pub fn grid(&self) -> [f64; 4] {
        self.grid
    }

    /// Zoom out (`dir` > 0) or in (`dir` < 0) by `factor`, about the vertical
    /// line `x = centre` and the middle of the view vertically (`scale`).
    pub fn zoom(&mut self, dir: i8, centre: f64, factor: f64) {
        let k = match dir.signum() {
            1 => factor,
            -1 => 1.0 / factor,
            _ => return,
        };
        let c = centre;
        let cy = (self.ymin + self.ymax) / 2.0;
        self.xmin = c - k * (c - self.xmin);
        self.xmax = c + k * (-c + self.xmax);
        self.ymin = cy - k * (cy - self.ymin);
        self.ymax = cy + k * (self.ymax - cy);
        self.xc = (self.xmax - self.xmin) / self.width;
        self.yc = (self.ymax - self.ymin) / self.height;
    }

    /// Move the window by `x` and `y` times its width and height: right and
    /// up when positive, so the plot moves left and down (`xshift`, `yshift`).
    ///
    /// As in C, each edge moves by a fraction of the window as it is when that
    /// edge moves, so the window shrinks by a factor of `1 - x²` (or grows by
    /// `1 + x²`): 1e-4 for a key press.
    pub fn pan(&mut self, x: f64, y: f64) {
        shift(&mut self.xmin, &mut self.xmax, x);
        shift(&mut self.ymin, &mut self.ymax, y);
    }

    /// The window: `[xmin, xmax, ymin, ymax]`.
    pub fn window(&self) -> [f64; 4] {
        [self.xmin, self.xmax, self.ymin, self.ymax]
    }

    /// Plane units per pixel, `[xc, yc]`.
    pub fn scale(&self) -> [f64; 2] {
        [self.xc, self.yc]
    }

    /// Window size in pixels.
    pub fn size(&self) -> (f64, f64) {
        (self.width, self.height)
    }
}

/// `xshift`/`yshift` on one axis: the low edge first, then the high edge by
/// the new width.
fn shift(lo: &mut f64, hi: &mut f64, by: f64) {
    if by > 0.0 {
        *lo += by * (*hi - *lo);
        *hi += by * (*hi - *lo);
    } else if by < 0.0 {
        let by = -by;
        *lo -= by * (*hi - *lo);
        *hi -= by * (*hi - *lo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_view_is_centred() {
        let plane = Plane::new(800.0, 700.0);
        assert_eq!(plane.window(), [-4.0, 4.0, -3.5, 3.5]);
        assert_eq!(plane.scale(), [0.01, 0.01]);
        assert_eq!(Plane::centred(800.0, 700.0, 0.0), plane);
        let moved = Plane::centred(800.0, 700.0, 10.0);
        assert_eq!(moved.window(), [6.0, 14.0, -3.5, 3.5]);
        assert_eq!((moved.scale(), moved.level()), (plane.scale(), 0));
    }

    #[test]
    fn resizing_keeps_the_centre_and_scale() {
        let mut plane = Plane::new(800.0, 700.0);
        plane.pan(0.25, -0.5);
        let [x0, x1, y0, y1] = plane.window();
        let centre = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        plane.resize(400.0, 100.0);
        let [x0, x1, y0, y1] = plane.window();
        assert_eq!(((x0 + x1) / 2.0, (y0 + y1) / 2.0), centre);
        assert!((x1 - x0 - 4.0).abs() < 1e-12 && (y1 - y0 - 1.0).abs() < 1e-12);
        assert_eq!(plane.scale(), [0.01, 0.01]);
    }

    #[test]
    fn zoom_in_then_out_restores_the_scale() {
        let mut plane = Plane::new(800.0, 700.0);
        plane.zoom(-1, 0.0, 1.1);
        let [x0, x1, ..] = plane.window();
        assert!((x1 - x0 - 8.0 / 1.1).abs() < 1e-12);
        assert!((plane.scale()[0] - 0.01 / 1.1).abs() < 1e-15);
        plane.zoom(1, 0.0, 1.1);
        assert!((plane.scale()[0] - 0.01).abs() < 1e-15);
        plane.zoom(0, 0.0, 1.1);
        assert!(
            (plane.scale()[0] - 0.01).abs() < 1e-15,
            "dir 0 does nothing"
        );
    }

    #[test]
    fn zoom_keeps_the_centre_line_fixed() {
        let mut plane = Plane::new(800.0, 700.0);
        // x = 2 stays at the same fraction of the window.
        let at = |p: &Plane| {
            let [x0, x1, ..] = p.window();
            (2.0 - x0) / (x1 - x0)
        };
        let before = at(&plane);
        plane.zoom(1, 2.0, 1.5);
        assert!((at(&plane) - before).abs() < 1e-12);
    }

    #[test]
    fn panning_moves_the_window_like_c() {
        let mut plane = Plane::new(800.0, 700.0);
        plane.pan(0.01, 0.0);
        // xmax moves by the width after xmin has moved.
        let xmin = -4.0 + 0.01 * 8.0;
        assert_eq!(plane.window()[..2], [xmin, 4.0 + 0.01 * (4.0 - xmin)]);
        plane.pan(0.0, -0.01);
        let ymin = -3.5 - 0.01 * 7.0;
        let [.., y0, y1] = plane.window();
        assert_eq!([y0, y1], [ymin, 3.5 - 0.01 * (3.5 - ymin)]);
        assert_eq!(plane.scale(), [0.01, 0.01], "the scale is not updated");
    }

    #[test]
    fn the_grid_level_follows_the_view_a_step_per_frame() {
        let mut plane = Plane::new(800.0, 700.0);
        assert_eq!((plane.level(), plane.grid()), (0, plane.window()));
        // Eight zooms in by 1.1: under half as wide (1.1^8 = 2.14).
        for _ in 0..7 {
            plane.zoom(-1, 0.0, 1.1);
            plane.follow_grid();
        }
        assert_eq!(plane.level(), 0);
        plane.zoom(-1, 0.0, 1.1);
        plane.follow_grid();
        assert_eq!((plane.level(), plane.grid()), (1, plane.window()));
        // A frame later, nothing: the level is set at this view.
        plane.follow_grid();
        assert_eq!(plane.level(), 1);
        // Out by 1.1^16 at once: 4.6 times as wide, but a step per frame.
        for _ in 0..16 {
            plane.zoom(1, 0.0, 1.1);
        }
        plane.follow_grid();
        assert_eq!(plane.level(), 0);
        plane.follow_grid();
        assert_eq!(plane.level(), 0, "set at this view");
        for _ in 0..7 {
            plane.zoom(1, 0.0, 1.1);
            plane.follow_grid();
        }
        assert_eq!(plane.level(), 0);
        plane.zoom(1, 0.0, 1.1);
        plane.follow_grid();
        assert_eq!(plane.level(), -1);
    }

    #[test]
    fn resizing_keeps_the_level_and_sets_the_grid_window() {
        let mut plane = Plane::new(800.0, 700.0);
        for _ in 0..8 {
            plane.zoom(1, 0.0, 1.1);
        }
        plane.follow_grid();
        assert_eq!(plane.level(), -1);
        plane.resize(1600.0, 1400.0);
        assert_eq!((plane.level(), plane.grid()), (-1, plane.window()));
        plane.follow_grid();
        assert_eq!(plane.level(), -1);
        let parts = Plane::from_parts(
            plane.size(),
            plane.window(),
            plane.scale(),
            plane.level(),
            plane.grid(),
        );
        assert_eq!(parts, plane);
    }
}
