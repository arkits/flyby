//! A continuous local clock shared across aircraft, camera cuts and display acts.
use crate::gpu::scene::Weather;

#[derive(Default)]
pub(super) struct Environment {
    previous_ms: Option<f64>,
    start: Option<f64>,
    hour: f64,
    elapsed: f64,
    pub sample: Weather,
}

impl Environment {
    pub fn clock(&self) -> String {
        let m = (self.hour * 60.0) as u32;
        format!("{:02}:{:02}", m / 60, m % 60)
    }

    pub fn update(&mut self, ms: f64, start: f64, minutes: f64, pattern: usize) -> f64 {
        let dt = (ms - self.previous_ms.replace(ms).unwrap_or(ms)).max(0.0) / 1000.0;
        self.elapsed += dt;
        if self.start.replace(start) != Some(start) {
            self.hour = start % 24.0;
        } else if minutes > 0.0 {
            self.hour = (self.hour + dt * 0.4 / minutes) % 24.0;
        }
        let angle = (self.hour - 12.0) * std::f64::consts::PI / 12.0;
        let height = libm::cos(angle);
        let smooth = |x: f64| {
            let t = x.clamp(0.0, 1.0);
            (t * t * (3.0 - 2.0 * t)) as f32
        };
        // Cloud and moisture fronts have different periods, independent of day length.
        let front = 0.5 + 0.35 * libm::sin(self.elapsed / 60.0) + 0.15 * libm::sin(self.elapsed / 23.0);
        let (cover, rain, mist) = match pattern {
            1 => (0.0, 0.0, 0.0),
            2 => (1.0, 0.0, 0.0),
            3 => (2.2, 0.0, 0.35),
            4 => (2.3, 1.0, 0.6),
            5 => (1.7, 0.0, 1.0),
            _ => (
                0.25 + 1.95 * smooth((front - 0.1) / 0.95),
                smooth((front - 0.72) / 0.19),
                0.62 * smooth((front - 0.57) / 0.38) + 0.32 * smooth((-0.75 - libm::sin(self.elapsed / 43.0)) / 0.25),
            ),
        };
        self.sample = Weather {
            seconds: self.elapsed as f32,
            light: [
                libm::sin(angle) as f32 * height.signum() as f32,
                (height.abs() as f32 * 0.84).max(0.06),
                0.44,
            ],
            day: smooth((height + 0.16) / 0.43),
            dusk: smooth(1.0 - (height - 0.04).abs() / 0.32),
            cover,
            rain,
            mist,
        };
        dt
    }
}
