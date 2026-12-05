//! Pure screen math: where the crab perches, how it snaps, and how the card opens.
//! Everything is in *physical* pixels. No Windows APIs here, so it's easy to unit test.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    #[allow(dead_code)] // used by the Windows-only code
    pub fn contains_point(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

/// Everything we know about the monitor the crab is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Env {
    /// Whole monitor.
    pub monitor: Rect,
    /// Monitor minus the taskbar.
    pub work: Rect,
    /// Notification area (clock + tray icons), if we could find it on this monitor.
    pub tray: Option<Rect>,
    /// DPI scale, e.g. 1.0, 1.25, 1.5.
    pub scale: f64,
}

impl Env {
    /// Which edge the taskbar is on, worked out from the gap between monitor and work area.
    /// `None` when the taskbar is auto-hidden or on another monitor.
    pub fn taskbar_edge(&self) -> Option<Edge> {
        let gaps = [
            (self.monitor.bottom() - self.work.bottom(), Edge::Bottom),
            (self.work.y - self.monitor.y, Edge::Top),
            (self.work.x - self.monitor.x, Edge::Left),
            (self.monitor.right() - self.work.right(), Edge::Right),
        ];
        gaps.iter()
            .filter(|(g, _)| *g > 0)
            .max_by_key(|(g, _)| *g)
            .map(|(_, e)| *e)
    }

    pub fn px(&self, logical: f64) -> i32 {
        (logical * self.scale).round() as i32
    }
}

/// Default "perched on the taskbar, just left of the tray" position (top-left of the crab box).
pub fn perch(env: &Env, crab: i32) -> (i32, i32) {
    let margin = env.px(16.0);
    let w = env.work;
    match env.taskbar_edge() {
        Some(Edge::Bottom) | None => {
            let right_limit = env
                .tray
                .filter(|t| t.y >= w.bottom() - env.px(8.0))
                .map(|t| t.x)
                .unwrap_or(w.right() - env.px(220.0));
            (right_limit - crab - margin, w.bottom() - crab)
        }
        Some(Edge::Top) => {
            let right_limit = env.tray.map(|t| t.x).unwrap_or(w.right() - env.px(220.0));
            (right_limit - crab - margin, w.y)
        }
        Some(Edge::Left) => {
            let bottom_limit = env.tray.map(|t| t.y).unwrap_or(w.bottom() - env.px(220.0));
            (w.x, bottom_limit - crab - margin)
        }
        Some(Edge::Right) => {
            let bottom_limit = env.tray.map(|t| t.y).unwrap_or(w.bottom() - env.px(220.0));
            (w.right() - crab, bottom_limit - crab - margin)
        }
    }
}

/// After a drag: keep the crab on screen and snap to nearby work-area edges.
pub fn snap(env: &Env, x: i32, y: i32, crab: i32) -> (i32, i32) {
    let th = env.px(24.0);
    let w = env.work;
    let m = env.monitor;
    // Keep fully on the monitor first
    let mut nx = x.clamp(m.x, m.right() - crab);
    let mut ny = y.clamp(m.y, m.bottom() - crab);
    if (nx - w.x).abs() < th {
        nx = w.x;
    }
    if (w.right() - (nx + crab)).abs() < th {
        nx = w.right() - crab;
    }
    if (ny - w.y).abs() < th {
        ny = w.y;
    }
    // Dropped onto (or into) the taskbar → stand on its top edge
    if ny + crab > w.bottom() - th {
        ny = w.bottom() - crab;
    }
    (nx, ny)
}

/// Window placement for the collapsed or expanded state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Window rectangle on screen.
    pub window: Rect,
    /// Crab and card positions inside the window.
    pub crab: (i32, i32),
    pub card: Rect,
    pub grow_up: bool,
    pub grow_left: bool,
}

pub fn place(env: &Env, crab_pos: (i32, i32), crab: i32, card: Option<(i32, i32)>) -> Placement {
    let (cx, cy) = crab_pos;
    let Some((cw, ch)) = card else {
        return Placement {
            window: Rect::new(cx, cy, crab, crab),
            crab: (0, 0),
            card: Rect::new(0, 0, 0, 0),
            grow_up: true,
            grow_left: true,
        };
    };
    let gap = env.px(6.0);
    let m = env.monitor;
    let grow_up = cy + crab / 2 > m.y + m.h / 2;
    let grow_left = cx + crab / 2 > m.x + m.w / 2;

    let ww = cw.max(crab);
    let wh = ch + gap + crab;
    let mut wx = if grow_left { cx + crab - ww } else { cx };
    let mut wy = if grow_up { cy + crab - wh } else { cy };
    // Keep the window on the monitor; the crab keeps its screen position.
    wx = wx.clamp(m.x, (m.right() - ww).max(m.x));
    wy = wy.clamp(m.y, (m.bottom() - wh).max(m.y));

    let crab_in = (cx - wx, cy - wy);
    let card_y = if grow_up { crab_in.1 - gap - ch } else { crab_in.1 + crab + gap };
    Placement {
        window: Rect::new(wx, wy, ww, wh),
        crab: crab_in,
        card: Rect::new(0, card_y.max(0), ww, ch),
        grow_up,
        grow_left,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_1080p(scale: f64) -> Env {
        let tb = (48.0 * scale) as i32;
        Env {
            monitor: Rect::new(0, 0, 1920, 1080),
            work: Rect::new(0, 0, 1920, 1080 - tb),
            tray: Some(Rect::new(1700, 1080 - tb, 220, tb)),
            scale,
        }
    }

    #[test]
    fn perches_on_bottom_taskbar_left_of_tray() {
        let env = env_1080p(1.0);
        let (x, y) = perch(&env, 64);
        assert_eq!(y + 64, 1032, "feet on the taskbar's top edge");
        assert_eq!(x, 1700 - 64 - 16);
    }

    #[test]
    fn perch_respects_dpi() {
        let env = env_1080p(1.5);
        let crab = env.px(64.0);
        let (x, y) = perch(&env, crab);
        assert_eq!(y + crab, env.work.bottom());
        assert_eq!(x, 1700 - crab - env.px(16.0));
    }

    #[test]
    fn detects_taskbar_edges() {
        let mut env = env_1080p(1.0);
        assert_eq!(env.taskbar_edge(), Some(Edge::Bottom));
        env.work = Rect::new(0, 48, 1920, 1032);
        assert_eq!(env.taskbar_edge(), Some(Edge::Top));
        env.work = Rect::new(0, 0, 1920, 1080);
        assert_eq!(env.taskbar_edge(), None);
    }

    #[test]
    fn snaps_to_edges_and_taskbar() {
        let env = env_1080p(1.0);
        assert_eq!(snap(&env, 10, 500, 64), (0, 500));
        assert_eq!(snap(&env, 800, 1000, 64), (800, 1032 - 64));
        assert_eq!(snap(&env, -500, -500, 64), (0, 0));
    }

    #[test]
    fn card_grows_up_and_left_from_bottom_right() {
        let env = env_1080p(1.0);
        let p = place(&env, (1620, 968), 64, Some((360, 220)));
        assert!(p.grow_up && p.grow_left);
        // Crab stays put on screen
        assert_eq!(p.window.x + p.crab.0, 1620);
        assert_eq!(p.window.y + p.crab.1, 968);
        assert_eq!(p.card.y, 0);
    }

    #[test]
    fn card_grows_down_and_right_from_top_left() {
        let env = env_1080p(1.0);
        let p = place(&env, (0, 0), 64, Some((360, 220)));
        assert!(!p.grow_up && !p.grow_left);
        assert_eq!(p.crab, (0, 0));
        assert_eq!(p.card.y, 64 + 6);
    }
}
