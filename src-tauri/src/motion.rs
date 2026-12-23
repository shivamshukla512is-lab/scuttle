//! How the crab moves: strolling, falling, gliding home, and flying when you throw him. Pure maths in physical pixels with real
//! elapsed time, so it looks the same at any refresh rate and is easy to unit test.

use std::collections::VecDeque;

/// Logical px, seconds.
const WALK_SPEED: f64 = 44.0;
const WALK_ACCEL: f64 = 180.0;
const GRAVITY: f64 = 2600.0;
/// How quickly a glide closes the distance; higher is snappier.
const GLIDE: f64 = 11.0;
/// How far from home the crab strolls, and the shortest walk worth taking.
const RANGE: f64 = 140.0;
const MIN_WALK: f64 = 36.0;

/// Let go slower than this and he's simply put down where he is.
const THROW_SPEED: f64 = 700.0;
const MAX_THROW: f64 = 3000.0;
/// His speed when you let go is measured over this long, so one jumpy mouse report can't fling him.
const SWING: f64 = 0.06;
/// Hits a side of the screen faster than this: he sticks to it, sliding down, and is dizzy after.
/// Only the first time, or a throw into a corner would keep stopping.
const HARD_HIT: f64 = 600.0;
const STUCK: f64 = 0.24;
const DAZED: f64 = 1.6;
/// Lands faster than this: he bounces.
const HARD_LANDING: f64 = 350.0;
const SKID_BRAKE: f64 = 1600.0;
/// Flights move in steps this small whatever the screen's refresh rate, so where he'll land is
/// known the moment he's thrown.
const TICK: f64 = 0.001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Still,
    Walk,
    Fall,
    /// Tumbling through the air.
    Thrown,
    /// Flat against a side of the screen.
    Hit,
    /// Sliding to a stop along the bottom.
    Skid,
    /// Seeing stars after hitting a side.
    Dazed,
}

/// The space a thrown crab bounces around in: where his top-left corner can go.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub floor: f64,
}

#[derive(Debug, Clone, Copy)]
struct Flight {
    pos: (f64, f64),
    vel: (f64, f64),
    room: Room,
    scale: f64,
    /// Time not yet used up by a whole tick.
    spare: f64,
    /// How much longer he sticks to the side he hit.
    stuck: f64,
    grounded: bool,
    hit_side: bool,
}

impl Flight {
    fn tick(&mut self) {
        let (s, r) = (self.scale, self.room);
        if self.stuck > 0.0 {
            self.stuck -= TICK;
            self.vel.1 += 0.3 * GRAVITY * s * TICK;
        } else {
            self.vel.1 += GRAVITY * s * TICK;
            self.pos.0 += self.vel.0 * TICK;
        }
        self.pos.1 += self.vel.1 * TICK;

        let outward = (self.pos.0 <= r.left && self.vel.0 < 0.0) || (self.pos.0 >= r.right && self.vel.0 > 0.0);
        self.pos.0 = self.pos.0.clamp(r.left, r.right);
        if outward {
            let hard = !self.hit_side && self.vel.0.abs() > HARD_HIT * s;
            self.vel.0 *= -0.35;
            if hard {
                self.vel.1 *= 0.4;
                self.stuck = STUCK;
                self.hit_side = true;
            }
        }
        if self.pos.1 < r.top {
            self.pos.1 = r.top;
            self.vel.1 = self.vel.1.abs() * 0.3;
        }
        self.grounded = false;
        if self.pos.1 >= r.floor {
            self.pos.1 = r.floor;
            self.stuck = 0.0;
            if self.vel.1 > HARD_LANDING * s {
                self.vel.1 *= -0.38;
                self.vel.0 *= 0.7;
            } else {
                self.grounded = true;
                self.vel.1 = 0.0;
                let brake = SKID_BRAKE * s * TICK;
                self.vel.0 -= self.vel.0.clamp(-brake, brake);
            }
        }
    }

    fn over(&self) -> bool {
        self.grounded && self.vel.0 == 0.0
    }

    fn mode(&self) -> Mode {
        if self.stuck > 0.0 {
            Mode::Hit
        } else if self.grounded {
            Mode::Skid
        } else if self.hit_side {
            Mode::Fall
        } else {
            Mode::Thrown
        }
    }

    /// Where he'll come to rest.
    fn landing(mut self) -> (i32, i32) {
        // Friction always stops him well within this.
        for _ in 0..30_000 {
            if self.over() {
                break;
            }
            self.tick();
        }
        (self.pos.0.round() as i32, self.pos.1.round() as i32)
    }
}

#[derive(Debug)]
pub struct Mover {
    pub pos: (f64, f64),
    vel: (f64, f64),
    /// Where the stroll is heading, as an offset from home (<= 0), and how long to pause first.
    stroll: f64,
    pause: f64,
    seed: u32,
    /// Where he's been carried lately, as (seconds, x, y). Just enough to tell how fast he's going.
    trail: VecDeque<(f64, f64, f64)>,
    flight: Option<Flight>,
    /// How much longer he sees stars.
    dazed: f64,
}

impl Mover {
    pub fn new(at: (i32, i32), seed: u32) -> Self {
        Self {
            pos: (at.0 as f64, at.1 as f64),
            vel: (0.0, 0.0),
            stroll: 0.0,
            pause: 0.0,
            seed: seed | 1,
            trail: VecDeque::new(),
            flight: None,
            dazed: 0.0,
        }
    }

    pub fn rounded(&self) -> (i32, i32) {
        (self.pos.0.round() as i32, self.pos.1.round() as i32)
    }

    /// Put the crab somewhere directly.
    pub fn carry_to(&mut self, x: f64, y: f64) {
        self.pos = (x, y);
        self.vel = (0.0, 0.0);
        self.stroll = 0.0;
        self.pause = 0.4;
        self.trail.clear();
        self.flight = None;
        self.dazed = 0.0;
    }

    /// Follow the mouse. `now` is in seconds, from any starting point.
    pub fn drag_to(&mut self, x: f64, y: f64, now: f64) {
        let mut trail = std::mem::take(&mut self.trail);
        self.carry_to(x, y);
        trail.push_back((now, x, y));
        // Keep one report from before the swing began, to measure from.
        while trail.len() > 2 && now - trail[1].0 >= SWING {
            trail.pop_front();
        }
        self.trail = trail;
    }

    /// Let go. If he was swung fast enough he takes off, and this says where he'll end up.
    pub fn throw(&mut self, room: Room, scale: f64) -> Option<(i32, i32)> {
        let trail = std::mem::take(&mut self.trail);
        let (from, to) = (trail.front()?, trail.back()?);
        let secs = to.0 - from.0;
        if secs <= 0.0 {
            return None;
        }
        let vel = ((to.1 - from.1) / secs, (to.2 - from.2) / secs);
        let speed = vel.0.hypot(vel.1);
        if speed < THROW_SPEED * scale {
            return None;
        }
        let k = (MAX_THROW * scale / speed).min(1.0);
        let flight = Flight {
            pos: (self.pos.0.clamp(room.left, room.right), self.pos.1.clamp(room.top, room.floor)),
            vel: (vel.0 * k, vel.1 * k),
            room,
            scale,
            spare: 0.0,
            stuck: 0.0,
            grounded: false,
            hit_side: false,
        };
        self.vel = flight.vel;
        self.flight = Some(flight);
        Some(flight.landing())
    }

    pub fn flying(&self) -> bool {
        self.flight.is_some()
    }

    fn fly(&mut self, mut f: Flight, dt: f64) -> Mode {
        f.spare += dt;
        while f.spare >= TICK && !f.over() {
            // Which way he's going, or which side he just hit.
            if f.stuck <= 0.0 && f.vel.0 != 0.0 {
                self.vel.0 = f.vel.0;
            }
            f.tick();
            f.spare -= TICK;
        }
        self.pos = f.pos;
        if !f.over() {
            self.flight = Some(f);
            return f.mode();
        }
        self.flight = None;
        self.vel = (0.0, 0.0);
        self.dazed = if f.hit_side { DAZED } else { 0.0 };
        Mode::Skid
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
        if let Some(f) = self.flight.take() {
            return self.fly(f, dt);
        }
        if self.dazed > 0.0 {
            self.dazed -= dt;
            return Mode::Dazed;
        }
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

    const ROOM: Room = Room { left: 0.0, right: 1856.0, top: 0.0, floor: 968.0 };

    /// Carry him at a steady speed (px/s) up to (900, 500), then let go.
    fn swing(vx: f64, vy: f64, fps: f64, scale: f64) -> (Mover, Option<(i32, i32)>) {
        let mut m = Mover::new((0, 0), 7);
        for i in 0..=30 {
            let t = (i - 30) as f64 / fps;
            m.drag_to(900.0 + vx * t, 500.0 + vy * t, 5.0 + t);
        }
        let landing = m.throw(ROOM, scale);
        (m, landing)
    }

    fn fly(m: &mut Mover, home: (i32, i32), fps: f64) -> Vec<(Mode, (f64, f64))> {
        (0..(8.0 * fps) as usize).map(|_| (m.step(home, false, 500.0, 1.0, 1.0 / fps), m.pos)).collect()
    }

    #[test]
    fn a_gentle_drop_is_not_a_throw() {
        assert_eq!(swing(400.0, -300.0, 60.0, 1.0).1, None);
        assert_eq!(swing(900.0, 0.0, 60.0, 1.5).1, None, "the same hand movement on a scaled screen");
    }

    #[test]
    fn stopping_before_letting_go_is_not_a_throw() {
        let (mut m, _) = swing(0.0, 0.0, 60.0, 1.0);
        for i in 0..10 {
            m.drag_to(200.0 * i as f64, 500.0, 10.0 + i as f64 / 60.0);
        }
        for i in 10..16 {
            m.drag_to(1800.0, 500.0, 10.0 + i as f64 / 60.0);
        }
        assert_eq!(m.throw(ROOM, 1.0), None);
    }

    #[test]
    fn lands_where_it_said_at_any_refresh_rate() {
        for fps in [30.0, 60.0, 144.0] {
            for v in [(1200.0, -900.0), (-2600.0, -400.0), (300.0, 2500.0), (9000.0, -9000.0)] {
                let (mut m, landing) = swing(v.0, v.1, fps, 1.0);
                let home = landing.expect("that's a throw");
                assert_eq!(home.1, 968, "on the taskbar");
                let path = fly(&mut m, home, fps);
                assert!(path.iter().all(|(_, p)| (0.0..=1856.0).contains(&p.0) && (0.0..=968.0).contains(&p.1)));
                assert!(!path.iter().any(|(s, _)| *s == Mode::Walk), "no shuffling over afterwards");
                for w in path.windows(2) {
                    let step = (w[1].1.0 - w[0].1.0).hypot(w[1].1.1 - w[0].1.1);
                    assert!(step <= 1.6 * MAX_THROW / fps, "no jumps: {step} px at {fps} fps");
                }
                assert_eq!(path.last().unwrap(), &(Mode::Still, (home.0 as f64, 968.0)));
            }
        }
    }

    #[test]
    fn a_hard_throw_hits_the_side_and_leaves_him_dizzy() {
        for (v, side) in [(-2600.0, 0.0), (2600.0, 1856.0)] {
            let (mut m, home) = swing(v, -300.0, 60.0, 1.0);
            let path = fly(&mut m, home.unwrap(), 60.0);
            let mut order: Vec<Mode> = path.iter().map(|(s, _)| *s).collect();
            order.dedup();
            assert_eq!(&order[..3], &[Mode::Thrown, Mode::Hit, Mode::Fall]);
            assert_eq!(&order[order.len() - 2..], &[Mode::Dazed, Mode::Still]);
            assert!(path.iter().filter(|(s, _)| *s == Mode::Hit).all(|(_, p)| p.0 == side));
        }
    }

    #[test]
    fn a_throw_into_a_corner_sticks_only_once_and_keeps_moving() {
        for v in [(-2800.0, 1500.0), (2800.0, 1500.0), (-2000.0, -2200.0), (2500.0, -1800.0)] {
            let (mut m, home) = swing(v.0, v.1, 60.0, 1.0);
            let path = fly(&mut m, home.unwrap(), 60.0);
            let mut order: Vec<Mode> = path.iter().map(|(s, _)| *s).collect();
            order.dedup();
            assert_eq!(order.iter().filter(|s| **s == Mode::Hit).count(), 1);
            for w in path.windows(2).filter(|w| w[0].0 == Mode::Hit && w[1].0 == Mode::Hit) {
                assert!(w[0].1 != w[1].1, "slides rather than freezes");
            }
        }
    }

    #[test]
    fn knows_which_side_it_hit() {
        for v in [-2600.0, 2600.0] {
            let (mut m, home) = swing(v, -300.0, 60.0, 1.0);
            while m.step(home.unwrap(), false, 500.0, 1.0, 1.0 / 60.0) != Mode::Hit {}
            assert_eq!(m.heading_left(), v < 0.0);
        }
    }

    #[test]
    fn a_short_toss_just_lands() {
        let (mut m, home) = swing(500.0, -700.0, 60.0, 1.0);
        let path = fly(&mut m, home.unwrap(), 60.0);
        assert!(!path.iter().any(|(s, _)| matches!(s, Mode::Hit | Mode::Dazed)));
    }

    #[test]
    fn can_be_caught() {
        let (mut m, _) = swing(2000.0, -900.0, 60.0, 1.0);
        m.step((0, 968), false, 500.0, 1.0, 0.1);
        assert!(m.flying());
        m.drag_to(300.0, 300.0, 9.0);
        assert!(!m.flying());
        assert_eq!(m.throw(ROOM, 1.0), None, "forgets the last swing");
    }
}
