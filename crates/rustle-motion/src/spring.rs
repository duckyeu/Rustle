use std::f32::consts::TAU;

/// How a movement feels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// Speed, in radians per second.
    omega: f32,
    /// 1 glides into place, less swings past the target first.
    damping: f32,
}

impl Spring {
    /// `response` is roughly how long the movement takes, in seconds. `bounce` goes
    /// from 0 (none) to 0.9 (a lot).
    pub fn new(response: f32, bounce: f32) -> Self {
        Self {
            omega: TAU / response.max(0.01),
            damping: 1.0 - bounce.clamp(0.0, 0.9),
        }
    }

    /// Hover, press and focus.
    pub fn quick() -> Self {
        Self::new(0.20, 0.0)
    }

    /// Pages, panels and lists.
    pub fn smooth() -> Self {
        Self::new(0.42, 0.0)
    }

    /// Something appears that deserves attention, such as a new like.
    pub fn lively() -> Self {
        Self::new(0.45, 0.25)
    }

    /// Distance from the target and speed after `time`, given both at the start.
    fn solve(self, distance: f32, velocity: f32, time: f32) -> (f32, f32) {
        let decay = self.damping * self.omega;
        let fade = (-decay * time).exp();
        if self.damping >= 0.999 {
            let slope = velocity + decay * distance;
            let now = distance + slope * time;
            return (now * fade, (slope - decay * now) * fade);
        }
        let swing = self.omega * (1.0 - self.damping * self.damping).sqrt();
        let other = (velocity + decay * distance) / swing;
        let (sin, cos) = (swing * time).sin_cos();
        let now = distance * cos + other * sin;
        let slope = swing * (other * cos - distance * sin);
        (now * fade, (slope - decay * now) * fade)
    }
}

/// A number that moves to its target. It can be sent somewhere else at any moment and
/// carries its speed along, so interrupting a movement never makes it jump.
#[derive(Debug, Clone, Copy)]
pub struct Motion {
    spring: Spring,
    target: f32,
    /// Distance from the target and speed when the current movement began.
    distance: f32,
    velocity: f32,
    started: f64,
}

impl Motion {
    pub fn resting(value: f32) -> Self {
        Self {
            spring: Spring::smooth(),
            target: value,
            distance: 0.0,
            velocity: 0.0,
            started: 0.0,
        }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn go(&mut self, now: f64, target: f32, spring: Spring) {
        let (value, velocity) = self.sample(now);
        *self = Self {
            spring,
            target,
            distance: value - target,
            velocity,
            started: now,
        };
    }

    /// The value and its speed per second.
    pub fn sample(&self, now: f64) -> (f32, f32) {
        let time = (now - self.started).max(0.0) as f32;
        let (distance, velocity) = self.spring.solve(self.distance, self.velocity, time);
        (self.target + distance, velocity)
    }

    pub fn value(&self, now: f64) -> f32 {
        self.sample(now).0
    }

    /// False once the rest of the movement is too small to see. The interface only
    /// has to redraw while something moves, which is what keeps it idle otherwise.
    pub fn is_moving(&self, now: f64) -> bool {
        const INVISIBLE: f32 = 0.0005;
        let (value, velocity) = self.sample(now);
        (value - self.target).abs() > INVISIBLE || velocity.abs() > INVISIBLE * 20.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn springs() -> [Spring; 4] {
        [
            Spring::quick(),
            Spring::smooth(),
            Spring::lively(),
            Spring::new(0.6, 0.9),
        ]
    }

    #[test]
    fn starts_where_it_was_and_ends_at_the_target() {
        for spring in springs() {
            let mut motion = Motion::resting(3.0);
            motion.go(10.0, -5.0, spring);
            assert!((motion.value(10.0) - 3.0).abs() < 1e-5);
            assert!((motion.value(25.0) + 5.0).abs() < 1e-3);
            assert!(motion.is_moving(10.05) && !motion.is_moving(25.0));
        }
    }

    #[test]
    fn gliding_springs_never_pass_the_target() {
        for spring in [Spring::quick(), Spring::smooth()] {
            let mut motion = Motion::resting(0.0);
            motion.go(0.0, 1.0, spring);
            let mut last = 0.0;
            for step in 0..400 {
                let value = motion.value(f64::from(step) * 0.005);
                assert!(value >= last - 1e-5 && value <= 1.0 + 1e-5);
                last = value;
            }
        }
    }

    #[test]
    fn turning_around_midway_keeps_position_and_speed() {
        for spring in springs() {
            let mut motion = Motion::resting(0.0);
            motion.go(0.0, 1.0, spring);
            let before = motion.sample(0.07);
            motion.go(0.07, 0.0, Spring::smooth());
            let after = motion.sample(0.07);
            assert!((before.0 - after.0).abs() < 1e-5 && (before.1 - after.1).abs() < 1e-3);
        }
    }

    #[test]
    fn reported_speed_matches_the_movement() {
        for spring in springs() {
            let mut motion = Motion::resting(0.0);
            motion.go(0.0, 1.0, spring);
            for step in 1..60 {
                let now = f64::from(step) * 0.01;
                let measured = (motion.value(now + 5e-4) - motion.value(now - 5e-4)) / 1e-3;
                assert!(
                    (measured - motion.sample(now).1).abs() < 0.15,
                    "{spring:?} at {now}"
                );
            }
        }
    }
}
