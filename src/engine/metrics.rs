//! Frame timing for the FPS counter and performance graph.

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// Wall time since the previous frame started.
    pub frame_ms: f32,
    /// Simulation + 3D rendering (`FlyBy::frame`).
    pub sim_ms: f32,
    /// Scaling and post-processing.
    pub post_ms: f32,
    /// UI and HUD drawing (of the previous frame).
    pub ui_ms: f32,
}

pub const HISTORY: usize = 240;

pub struct Metrics {
    pub samples: Vec<Sample>,
    head: usize,
    count: usize,
    last_start: Option<f64>,
    /// Smoothed values shown on screen, refreshed a few times a second.
    pub fps: f32,
    pub avg_ms: f32,
    pub min_ms: f32,
    pub max_ms: f32,
    pub low1_fps: f32,
    next_refresh: f64,
    pub frames: u64,
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics {
            samples: vec![Sample::default(); HISTORY],
            head: 0,
            count: 0,
            last_start: None,
            fps: 0.0,
            avg_ms: 0.0,
            min_ms: 0.0,
            max_ms: 0.0,
            low1_fps: 0.0,
            next_refresh: 0.0,
            frames: 0,
        }
    }
}

impl Metrics {
    /// Mark the start of a frame at wall time `now`; returns the frame delta.
    pub fn begin(&mut self, now: f64) -> f32 {
        let dt = self.last_start.map(|t| (now - t) as f32).unwrap_or(0.0);
        self.last_start = Some(now);
        dt
    }

    pub fn push(&mut self, s: Sample, now: f64) {
        self.samples[self.head] = s;
        self.head = (self.head + 1) % HISTORY;
        self.count = (self.count + 1).min(HISTORY);
        self.frames += 1;
        if now >= self.next_refresh {
            self.next_refresh = now + 250.0;
            self.refresh();
        }
    }

    /// Samples oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Sample> {
        let start = (self.head + HISTORY - self.count) % HISTORY;
        (0..self.count).map(move |i| &self.samples[(start + i) % HISTORY])
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn latest(&self) -> Sample {
        self.samples[(self.head + HISTORY - 1) % HISTORY]
    }

    fn refresh(&mut self) {
        // The last ~second of frames.
        let mut v: Vec<f32> = Vec::new();
        let mut total = 0.0;
        let all: Vec<f32> = self.iter().map(|s| s.frame_ms).filter(|&m| m > 0.0).collect();
        for &m in all.iter().rev() {
            v.push(m);
            total += m;
            if total >= 1000.0 {
                break;
            }
        }
        if v.is_empty() {
            return;
        }
        self.avg_ms = total / v.len() as f32;
        self.fps = 1000.0 / self.avg_ms;
        self.min_ms = v.iter().cloned().fold(f32::MAX, f32::min);
        self.max_ms = v.iter().cloned().fold(0.0, f32::max);
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let n = (sorted.len() / 100).max(1);
        let worst: f32 = sorted[..n].iter().sum::<f32>() / n as f32;
        self.low1_fps = 1000.0 / worst;
    }
}
