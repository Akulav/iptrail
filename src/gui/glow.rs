//! The highlight that glides to what is under the mouse and settles softly, like in Fast Apps. It asks
//! for more frames only while it is on its way: once it has settled nothing is drawn anymore.

use std::time::Instant;

use gpui::Window;

/// A highlight that moves up and down along things of the same height.
#[derive(Default)]
pub struct Glow {
    top: f32,
    speed: f32,
    alpha: f32,
    /// When it was last moved, while it is moving.
    last: Option<Instant>,
}

impl Glow {
    /// Moves on towards `target` (`None`: fades out). Returns where it is and how visible, if it is.
    pub fn follow(&mut self, target: Option<f32>, window: &Window) -> Option<(f32, f32)> {
        let now = Instant::now();
        // after a pause it starts with a short step, not with everything since then
        let time = self.last.map_or(1.0 / 120.0, |at| (now - at).as_secs_f32()).min(0.05);
        if self.step(target, time, super::native::animations()) {
            self.last = None;
        } else {
            self.last = Some(now);
            window.request_animation_frame();
        }
        (self.alpha > 0.0).then_some((self.top, self.alpha))
    }

    /// True once it has settled.
    fn step(&mut self, target: Option<f32>, time: f32, animate: bool) -> bool {
        let shown = if target.is_some() { 1.0 } else { 0.0 };
        if let Some(target) = target {
            // it appears where it is needed, instead of coming from where it was long ago
            if !animate || self.alpha < 0.05 {
                (self.top, self.speed) = (target, 0.0);
            }
        }
        if !animate {
            self.alpha = shown;
            return true;
        }
        self.alpha += (shown - self.alpha) * (1.0 - (-time / 0.028).exp());
        if (self.alpha - shown).abs() < 0.01 {
            self.alpha = shown;
        }
        let Some(target) = target else { return self.alpha == shown };

        let pull = std::f32::consts::TAU / 0.11;
        let steps = (time * 500.0).ceil().max(1.0);
        let dt = time / steps;
        for _ in 0..steps as usize {
            self.speed += (-pull * pull * (self.top - target) - 1.8 * pull * self.speed) * dt;
            self.top += self.speed * dt;
        }
        if (self.top - target).abs() < 0.1 && self.speed.abs() < 4.0 {
            (self.top, self.speed) = (target, 0.0);
        }
        self.top == target && self.alpha == shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_and_settles() {
        for rate in [30.0, 60.0, 144.0, 240.0] {
            let mut glow = Glow::default();
            while !glow.step(Some(42.0), 1.0 / rate, true) {}
            assert_eq!(glow.top, 42.0);
            let mut time = 0.0;
            while !glow.step(Some(420.0), 1.0 / rate, true) {
                assert!(glow.top < 430.0, "{rate}: it swings too far, {}", glow.top);
                time += 1.0 / rate;
                assert!(time < 0.6, "{rate}: it never settles");
            }
            assert_eq!((glow.top, glow.alpha), (420.0, 1.0));
            while !glow.step(None, 1.0 / rate, true) {}
            assert_eq!(glow.alpha, 0.0);
        }
    }

    #[test]
    fn jumps_without_animations() {
        let mut glow = Glow::default();
        assert!(glow.step(Some(84.0), 0.01, false));
        assert_eq!((glow.top, glow.alpha), (84.0, 1.0));
    }
}
