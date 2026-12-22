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
    pub fn covers(&self, o: &Rect) -> bool {
        self.x <= o.x && self.y <= o.y && self.right() >= o.right() && self.bottom() >= o.bottom()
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

/// Gap between the crab and its card, and the see-through margin that leaves room for the card's
/// shadow (logical px).
const CARD_GAP: f64 = 6.0;
const CARD_MARGIN: f64 = 14.0;

/// How the window is laid out around the crab.
///
/// The window is always big enough for the open card, so opening it never resizes anything (a
/// resize shows the crab in the wrong place for a frame). `region` says which parts are really
/// there: everything outside it is invisible and lets clicks through to the desktop.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    pub size: (i32, i32),
    /// Crab position inside the window. The same whether the card is open or closed.
    pub crab: (i32, i32),
    pub region: Vec<Rect>,
    /// Tallest card that still fits on the screen.
    pub card_max_h: i32,
    pub grow_up: bool,
    pub grow_left: bool,
}

/// `home` is where the crab lives, not where it has wandered to, so a stroll can't flip the layout.
/// `card_max` is the most the card may ever need; `card_h` is its current height while open.
pub fn place(env: &Env, home: (i32, i32), crab: i32, card_max: (i32, i32), card_h: Option<i32>) -> Placement {
    let (gap, margin) = (env.px(CARD_GAP), env.px(CARD_MARGIN));
    let (cx, cy) = home;
    let (m, w) = (env.monitor, env.work);
    let grow_up = cy + crab / 2 > m.y + m.h / 2;
    let grow_left = cx + crab / 2 > m.x + m.w / 2;

    let room = if grow_up { cy - w.y } else { w.bottom() - (cy + crab) } - gap - margin;
    let card_w = card_max.0.max(crab);
    let card_max_h = card_max.1.min(room).max(0);

    let size = (card_w + 2 * margin, crab + gap + card_max_h + margin);
    let crab_in = (
        if grow_left { margin + card_w - crab } else { margin },
        if grow_up { size.1 - crab } else { 0 },
    );
    let mut region = vec![Rect::new(crab_in.0, crab_in.1, crab, crab)];
    if let Some(h) = card_h {
        // The card, its shadow, and the gap down to the crab.
        let h = h.min(card_max_h) + gap + margin;
        let y = if grow_up { crab_in.1 - h } else { crab };
        region.push(Rect::new(0, y, size.0, h));
    }
    Placement { size, crab: crab_in, region, card_max_h, grow_up, grow_left }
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
        let p = place(&env, (1620, 968), 64, (360, 620), Some(220));
        assert!(p.grow_up && p.grow_left);
        assert_eq!(p.crab.1 + 64, p.size.1, "nothing hangs below the crab's feet");
        assert_eq!(p.region[1].bottom(), p.crab.1, "the card's area stops at the crab");
    }

    #[test]
    fn card_grows_down_and_right_from_top_left() {
        let env = env_1080p(1.0);
        let p = place(&env, (0, 0), 64, (360, 620), Some(220));
        assert!(!p.grow_up && !p.grow_left);
        assert_eq!(p.crab.1, 0);
        assert_eq!(p.region[1].y, 64);
    }

    #[test]
    fn opening_the_card_moves_nothing() {
        let env = env_1080p(1.5);
        let shut = place(&env, (1500, 900), 96, (540, 930), None);
        let open = place(&env, (1500, 900), 96, (540, 930), Some(400));
        assert_eq!((shut.size, shut.crab), (open.size, open.crab));
        assert_eq!(shut.region, vec![Rect::new(shut.crab.0, shut.crab.1, 96, 96)], "only the crab takes clicks");
    }

    #[test]
    fn card_height_is_capped_by_the_screen() {
        let env = env_1080p(1.0);
        let p = place(&env, (900, 560), 64, (360, 620), None);
        assert!(p.grow_up);
        assert_eq!(p.card_max_h, 560 - 6 - 14);
    }
}
