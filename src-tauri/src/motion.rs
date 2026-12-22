//! How the crab moves: strolling, falling, gliding home. Pure maths in physical pixels with real
//! elapsed time, so it looks the same at any refresh rate and is easy to unit test.

/// Logical px, seconds.
const WALK_SPEED: f64 = 44.0;
const WALK_ACCEL: f64 = 180.0;
const GRAVITY: f64 = 2600.0;
/// How quickly a glide closes the distance; higher is snappier.
const GLIDE: f64 = 11.0;
/// How far from home the crab strolls, and the shortest walk worth taking.
const RANGE: f64 = 140.0;
const MIN_WALK: f64 = 36.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Still,
    Walk,
    Fall,
}

#[derive(Debug)]
pub struct Mover {
    pub pos: (f64, f64),
    vel: (f64, f64),
    /// Where the stroll is heading, as an offset from home (<= 0), and how long to pause first.
    stroll: f64,
    pause: f64,
    seed: u32,
}

impl Mover {
    pub fn new(at: (i32, i32), seed: u32) -> Self {
        Self { pos: (at.0 as f64, at.1 as f64), vel: (0.0, 0.0), stroll: 0.0, pause: 0.0, seed: seed | 1 }
    }

    pub fn rounded(&self) -> (i32, i32) {
        (self.pos.0.round() as i32, self.pos.1.round() as i32)
    }

    /// Put the crab somewhere directly (while it's being dragged).
    pub fn carry_to(&mut self, x: f64, y: f64) {
        self.pos = (x, y);
        self.vel = (0.0, 0.0);
        self.stroll = 0.0;
        self.pause = 0.4;
    }

    /// 0.0..1.0
    fn random(&mut self) -> f64 {
        // xorshift32
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f64 / u32::MAX as f64
    }

    /// Advance by `dt` seconds. `room` is how far left of home the screen allows.
    pub fn step(&mut self, home: (i32, i32), strolling: bool, room: f64, scale: f64, dt: f64) -> Mode {
        let home = (home.0 as f64, home.1 as f64);

        // Up or down first: drop with gravity, or glide up.
        let dy = home.1 - self.pos.1;
        if dy > 0.5 {
            self.vel.1 += GRAVITY * scale * dt;
            self.pos.1 = (self.pos.1 + self.vel.1 * dt).min(home.1);
            self.pos.0 += (home.0 - self.pos.0) * ease(dt);
            self.vel.0 = 0.0;
            return Mode::Fall;
        }
        self.vel.1 = 0.0;
        if dy < -0.5 {
            self.pos.1 += dy * ease(dt);
            self.pos.0 += (home.0 - self.pos.0) * ease(dt);
            return Mode::Fall;
        }
        self.pos.1 = home.1;

        let range = (RANGE * scale).min(room.max(0.0));
        let offset = self.pos.0 - home.0;
        // Too far to walk (home moved, or it was dropped away from an edge): glide over.
        if offset > 48.0 * scale || offset < -(RANGE + 48.0) * scale {
            self.pos.0 -= offset * ease(dt);
            self.vel.0 = 0.0;
            return Mode::Walk;
        }

        let goal = if strolling { self.stroll.max(-range) } else { 0.0 };
        let left = goal - offset;
        if left.abs() < 0.5 {
            self.pos.0 = home.0 + goal;
            self.vel.0 = 0.0;
            if strolling {
                self.pause -= dt;
                if self.pause <= 0.0 && range > MIN_WALK * scale {
                    // Wander somewhere new, far enough away to be worth the steps.
                    self.stroll = -self.random() * range;
                    if (self.stroll - goal).abs() < MIN_WALK * scale {
                        self.stroll = if goal < -range / 2.0 { 0.0 } else { -range };
                    }
                    self.pause = 0.8 + 2.2 * self.random();
                }
            } else {
                self.stroll = 0.0;
                self.pause = 0.0;
            }
            return Mode::Still;
        }
        // Speed up gently, and slow down in time to stop on the spot.
        let accel = WALK_ACCEL * scale;
        let top = (WALK_SPEED * scale).min((2.0 * accel * left.abs()).sqrt()).max(6.0 * scale);
        let want = top * left.signum();
        self.vel.0 += (want - self.vel.0).clamp(-accel * dt, accel * dt);
        let step = self.vel.0 * dt;
        self.pos.0 += if step.signum() == left.signum() && step.abs() > left.abs() { left } else { step };
        Mode::Walk
    }

    pub fn heading_left(&self) -> bool {
        self.vel.0 < 0.0
    }
}

fn ease(dt: f64) -> f64 {
    1.0 - (-GLIDE * dt).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: (i32, i32) = (1000, 900);

    /// Run for a while and return every (mode, position).
    fn run(m: &mut Mover, strolling: bool, room: f64, seconds: f64, fps: f64) -> Vec<(Mode, (f64, f64))> {
        (0..(seconds * fps) as usize)
            .map(|_| (m.step(HOME, strolling, room, 1.0, 1.0 / fps), m.pos))
            .collect()
    }

    #[test]
    fn stays_put_when_idle() {
        let mut m = Mover::new(HOME, 7);
        assert!(run(&mut m, false, 500.0, 2.0, 60.0).iter().all(|(s, p)| *s == Mode::Still && *p == (1000.0, 900.0)));
    }

    #[test]
    fn strolls_within_range_without_jumping() {
        for fps in [30.0, 60.0, 144.0] {
            let mut m = Mover::new(HOME, 7);
            let path = run(&mut m, true, 500.0, 60.0, fps);
            assert!(path.iter().any(|(_, p)| p.0 < 950.0), "it went somewhere");
            assert!(path.iter().any(|(s, _)| *s == Mode::Still), "it takes breaks");
            for w in path.windows(2) {
                assert!((w[1].1.0 - w[0].1.0).abs() <= WALK_SPEED / fps + 0.6, "no jumps at {fps} fps");
            }
            assert!(path.iter().all(|(_, p)| (860.0 - 0.6..=1000.6).contains(&p.0)));
        }
    }

    #[test]
    fn respects_the_edge_of_the_screen() {
        let mut m = Mover::new(HOME, 3);
        assert!(run(&mut m, true, 50.0, 60.0, 60.0).iter().all(|(_, p)| p.0 >= 949.4));
    }

    #[test]
    fn walks_home_when_work_stops() {
        let mut m = Mover::new((900, 900), 7);
        run(&mut m, false, 500.0, 6.0, 60.0);
        assert_eq!(m.rounded(), HOME);
    }

    #[test]
    fn falls_and_lands_exactly() {
        let mut m = Mover::new((1000, 600), 7);
        let path = run(&mut m, false, 500.0, 1.0, 60.0);
        assert_eq!(path[0].0, Mode::Fall);
        assert!(path.iter().all(|(_, p)| p.1 <= 900.0), "never sinks through the taskbar");
        assert_eq!(path.last().unwrap(), &(Mode::Still, (1000.0, 900.0)));
    }

    #[test]
    fn glides_when_home_moves() {
        let mut m = Mover::new((400, 900), 7);
        let path = run(&mut m, false, 500.0, 6.0, 60.0);
        assert!(path[0].1.0 < 550.0, "doesn't teleport");
        assert_eq!(m.rounded(), HOME);
    }
}
