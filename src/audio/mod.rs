//! Engine audio (an engine addition; the original was silent).
//!
//! The game computes a [`Mix`] each frame: one [`Voice`] per audible
//! aircraft (distance attenuation, Doppler shift, stereo pan, air
//! absorption, jet directivity) plus a wind voice that follows the
//! listener's speed.  The mix is pure data, so it is unit-tested here and
//! played by whichever back end the host has:
//!
//! * native: [`Synth`] (noise roar + turbine whine) on a `cpal` stream
//!   (`native.rs`);
//! * web: the page builds an equivalent WebAudio graph and receives the
//!   mix as a flat array ([`Mix::to_array`]); a worker has no
//!   `AudioContext`.

#[cfg(not(target_arch = "wasm32"))]
pub mod native;

use crate::sim::math::{Frame, V3};

/// Aircraft voices mixed at once (the loudest win).
pub const VOICES: usize = 6;
/// Speed of sound at sea level (m/s).
const C: f64 = 340.0;
/// Floats per voice in [`Mix::to_array`].
pub const VOICE_FLOATS: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    /// Linear amplitude (0 = silent).
    pub gain: f32,
    /// Doppler factor (1 = unshifted).
    pub pitch: f32,
    /// -1 left .. 1 right.
    pub pan: f32,
    /// Low-pass cutoff of the roar (Hz), before the Doppler shift.
    pub cutoff: f32,
    /// Turbine whine amplitude relative to `gain`.
    pub whine: f32,
    /// Engine speed 0..1 (sets the whine frequency).
    pub rpm: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub voices: [Voice; VOICES],
    pub wind: Voice,
    pub master: f32,
    pub simulator: bool,
}

impl Mix {
    /// `[master, wind (6), voices (6 each), simulator flag]` for the page's WebAudio graph.
    pub fn to_array(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(2 + VOICE_FLOATS * (VOICES + 1));
        out.push(self.master);
        for v in std::iter::once(&self.wind).chain(self.voices.iter()) {
            out.extend_from_slice(&[v.gain, v.pitch, v.pan, v.cutoff, v.whine, v.rpm]);
        }
        out.push(self.simulator as u8 as f32);
        out
    }
}

/// A sound source: an aircraft engine.
#[derive(Clone, Copy, Debug)]
pub struct Emitter {
    pub pos: V3,
    pub vel: V3,
    /// Nose direction (jets are loudest behind).
    pub fwd: V3,
    /// Engine output 0..1.
    pub power: f64,
    /// The listener sits in this aircraft's cockpit.
    pub inside: bool,
}

/// The camera as a listener.
#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub pos: V3,
    pub vel: V3,
    pub att: Frame,
}

/// The mix for a listener and a set of emitters.
pub fn mix(ear: &Listener, emitters: &[Emitter], master: f32, simulator: bool) -> Mix {
    let mut voices: Vec<Voice> = emitters.iter().map(|e| voice(ear, e, simulator)).collect();
    voices.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    let mut out = Mix {
        master,
        simulator,
        ..Mix::default()
    };
    for (slot, v) in out.voices.iter_mut().zip(voices) {
        *slot = v;
    }
    // wind: rushing air once the listener itself moves fast
    let s = ear.vel.len();
    let w = ((s - 25.0) / 260.0).clamp(0.0, 1.0);
    out.wind = Voice {
        gain: (w * libm::sqrt(w)) as f32 * 0.35,
        pitch: 1.0,
        pan: 0.0,
        cutoff: (250.0 + s * 9.0).min(6000.0) as f32,
        whine: 0.0,
        rpm: 0.0,
    };
    out
}

fn voice(ear: &Listener, e: &Emitter, simulator: bool) -> Voice {
    let rpm = e.power.clamp(0.0, 1.0);
    let loud = 0.35 + 0.65 * rpm;
    if e.inside {
        return Voice {
            gain: (0.22 * loud) as f32,
            pitch: 1.0,
            pan: 0.0,
            cutoff: (350.0 + 540.0 * rpm) as f32,
            whine: 0.5,
            rpm: rpm as f32,
        };
    }
    let d = e.pos - ear.pos;
    let dist = d.len().max(1.0);
    let to_ear = d * (-1.0 / dist); // source -> listener
                                    // Doppler: f' = f (c - v_listener.n) / (c - v_source.n)
    let num = C - ear.vel.dot(to_ear);
    let den = (C - e.vel.dot(to_ear)).max(C * 0.25);
    let pitch = (num / den).clamp(0.4, 2.5);
    // jets roar loudest behind the tail, quieter ahead of the nose
    let behind = -e.fwd.dot(to_ear);
    let directivity = 0.75 + 0.35 * behind;
    let atten = 60.0 / (60.0 + dist);
    let gain = loud * directivity * atten;
    // air absorbs the highs with distance
    let cutoff = 180.0 + if simulator { 2300.0 + 5200.0 * rpm * rpm } else { 7500.0 } * (500.0 / (500.0 + dist));
    let whine = 0.6 * (250.0 / (250.0 + dist)) * (0.5 + 0.5 * (-behind).max(0.0));
    let pan = ear.att.r.dot(d * (1.0 / dist));
    Voice {
        gain: gain as f32,
        pitch: pitch as f32,
        pan: pan.clamp(-1.0, 1.0) as f32,
        cutoff: cutoff as f32,
        whine: whine as f32,
        rpm: rpm as f32,
    }
}

/// Velocities from successive positions (the classic show and the
/// cameras have no velocity of their own).  A jump faster than any
/// aircraft (a camera cut, a new flight) reads as standing still.
#[derive(Default)]
pub struct Tracker {
    prev: Vec<V3>,
}

impl Tracker {
    pub fn velocities(&mut self, now: &[V3], dt: f64) -> Vec<V3> {
        let vel = now
            .iter()
            .enumerate()
            .map(|(i, p)| match self.prev.get(i) {
                Some(q) if dt > 1e-4 && self.prev.len() == now.len() => {
                    let v = (*p - *q) * (1.0 / dt);
                    if v.len() > 900.0 {
                        V3::default()
                    } else {
                        v
                    }
                }
                _ => V3::default(),
            })
            .collect();
        self.prev = now.to_vec();
        vel
    }
}

/// A software synthesiser for [`Mix`] (the native back end).  Parameters
/// glide towards each new mix, so frame-rate updates do not click.
pub struct Synth {
    rate: f32,
    cur: Mix,
    state: [VoiceState; VOICES + 1],
    seed: u32,
}

#[derive(Clone, Copy, Default)]
struct VoiceState {
    lp1: f32,
    lp2: f32,
    roar: f32,
    phase: f32,
    fan: f32,
}

impl Synth {
    pub fn new(rate: f32) -> Synth {
        Synth {
            rate,
            cur: Mix::default(),
            state: [VoiceState::default(); VOICES + 1],
            seed: 0x2545_f491,
        }
    }

    fn noise(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Fill interleaved `out` (`channels` per frame) heading for `target`.
    pub fn render(&mut self, target: &Mix, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        if frames == 0 {
            return;
        }
        // glide time constant ~40 ms, applied per block in small steps
        const STEP: usize = 32;
        let k = 1.0 - libm::expf(-(STEP as f32) / (0.04 * self.rate));
        let two_pi = 2.0 * std::f32::consts::PI;
        let mut f = 0;
        while f < frames {
            let n = STEP.min(frames - f);
            glide(&mut self.cur, target, k);
            let cur = self.cur;
            let master = cur.master;
            for i in 0..n {
                let (mut l, mut r) = (0.0f32, 0.0f32);
                for (vi, v) in std::iter::once(&cur.wind).chain(cur.voices.iter()).enumerate() {
                    if v.gain <= 1e-5 {
                        continue;
                    }
                    let wn = self.noise();
                    let rate = self.rate;
                    let st = &mut self.state[vi];
                    let fc = (v.cutoff * v.pitch).clamp(40.0, rate * 0.45);
                    let a = (two_pi * fc / rate).min(1.0);
                    st.lp1 += a * (wn - st.lp1);
                    st.lp2 += a * (st.lp1 - st.lp2);
                    let sim = target.simulator;
                    let roar_hz = if sim { 65.0 + 65.0 * v.rpm } else { 90.0 };
                    let ra = (two_pi * roar_hz * v.pitch / rate).min(1.0);
                    st.roar += ra * (wn - st.roar);
                    let mut s = if sim {
                        st.lp2 * 1.35 + st.roar * (2.4 + 1.6 * v.rpm)
                    } else {
                        st.lp2 * 1.6 + st.roar * 3.0
                    };
                    if v.whine > 0.0 {
                        // Fan and compressor turn at different rates. Both
                        // follow spool and Doppler, leaving wind unpitched.
                        if sim {
                            let fan_hz = (78.0 + 144.0 * v.rpm) * v.pitch;
                            st.fan = (st.fan + fan_hz / rate).fract();
                            let fan = libm::sinf(two_pi * st.fan) + 0.32 * libm::sinf(2.0 * two_pi * st.fan);
                            s += fan * (0.038 + 0.055 * v.rpm);
                        }
                        let hz = if sim {
                            490.0 + 1780.0 * v.rpm
                        } else {
                            600.0 + 2400.0 * v.rpm
                        } * v.pitch;
                        st.phase = (st.phase + hz / rate).fract();
                        let w = libm::sinf(two_pi * st.phase) + 0.3 * libm::sinf(2.0 * two_pi * st.phase);
                        s += w * v.whine * if sim { 0.09 } else { 0.12 };
                    }
                    s *= v.gain;
                    let p = (v.pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
                    l += s * libm::sqrtf(1.0 - p);
                    r += s * libm::sqrtf(p);
                }
                let l = libm::tanhf(l * master);
                let r = libm::tanhf(r * master);
                let o = &mut out[(f + i) * channels..(f + i + 1) * channels];
                if channels == 1 {
                    o[0] = 0.5 * (l + r);
                } else {
                    o[0] = l;
                    o[1] = r;
                    for x in &mut o[2..] {
                        *x = 0.0;
                    }
                }
            }
            f += n;
        }
    }
}

fn glide(cur: &mut Mix, target: &Mix, k: f32) {
    let g = |a: &mut f32, b: f32| *a += (b - *a) * k;
    g(&mut cur.master, target.master);
    for (c, t) in std::iter::once(&mut cur.wind)
        .chain(cur.voices.iter_mut())
        .zip(std::iter::once(&target.wind).chain(target.voices.iter()))
    {
        g(&mut c.gain, t.gain);
        g(&mut c.pitch, t.pitch);
        g(&mut c.pan, t.pan);
        g(&mut c.cutoff, t.cutoff);
        g(&mut c.whine, t.whine);
        g(&mut c.rpm, t.rpm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::math::{v3, UP};

    fn ear() -> Listener {
        Listener {
            pos: V3::default(),
            vel: V3::default(),
            att: Frame::look(v3(0.0, 0.0, 1.0), UP),
        }
    }

    fn jet(pos: V3, vel: V3) -> Emitter {
        Emitter {
            pos,
            vel,
            fwd: vel.norm(),
            power: 1.0,
            inside: false,
        }
    }

    #[test]
    fn doppler_rises_on_approach_and_falls_after() {
        let toward = mix(&ear(), &[jet(v3(0.0, 0.0, 500.0), v3(0.0, 0.0, -200.0))], 1.0, true);
        let away = mix(&ear(), &[jet(v3(0.0, 0.0, -500.0), v3(0.0, 0.0, -200.0))], 1.0, true);
        assert!(toward.voices[0].pitch > 1.5, "{:?}", toward.voices[0]);
        assert!(away.voices[0].pitch < 0.7, "{:?}", away.voices[0]);
    }

    #[test]
    fn distance_attenuates_and_pans() {
        let near = mix(&ear(), &[jet(v3(50.0, 0.0, 0.0), v3(0.0, 0.0, 1.0))], 1.0, true);
        let far = mix(&ear(), &[jet(v3(-3000.0, 0.0, 0.0), v3(0.0, 0.0, 1.0))], 1.0, true);
        assert!(near.voices[0].gain > 5.0 * far.voices[0].gain);
        assert!(near.voices[0].pan > 0.9 && far.voices[0].pan < -0.9);
        assert!(near.voices[0].cutoff > far.voices[0].cutoff);
    }

    #[test]
    fn loudest_voices_win_and_wind_follows_speed() {
        let jets: Vec<Emitter> = (0..10)
            .map(|i| jet(v3(0.0, 0.0, 100.0 * (i + 1) as f64), v3(1.0, 0.0, 0.0)))
            .collect();
        let m = mix(&ear(), &jets, 1.0, true);
        assert!(m.voices.windows(2).all(|w| w[0].gain >= w[1].gain));
        assert_eq!(m.wind.gain, 0.0);
        let mut fast = ear();
        fast.vel = v3(0.0, 0.0, 250.0);
        assert!(mix(&fast, &[], 1.0, true).wind.gain > 0.2);
    }

    #[test]
    fn simulator_spool_changes_spectrum_and_web_mix() {
        let mut engine = jet(v3(0.0, 0.0, 50.0), v3(0.0, 0.0, 1.0));
        let full = mix(&ear(), &[engine], 1.0, true);
        engine.power = 0.0;
        let idle = mix(&ear(), &[engine], 1.0, true);
        assert!(idle.voices[0].cutoff < full.voices[0].cutoff * 0.5);
        assert_eq!(full.to_array().last(), Some(&1.0));
        let classic = mix(&ear(), &[engine], 1.0, false);
        assert_eq!(classic.to_array().last(), Some(&0.0));
        assert_eq!(classic.voices[0].cutoff, full.voices[0].cutoff);
    }

    #[test]
    fn synth_renders_bounded_sound() {
        let m = mix(&ear(), &[jet(v3(30.0, 0.0, 30.0), v3(0.0, 0.0, -200.0))], 1.0, true);
        let mut s = Synth::new(48000.0);
        let mut buf = vec![0.0f32; 48000];
        s.render(&m, &mut buf, 2);
        let peak = buf.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
        let rms = libm::sqrtf(buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32);
        assert!(peak <= 1.0 && rms > 0.01, "peak {peak} rms {rms}");
        // silence stays silent
        let mut s = Synth::new(48000.0);
        s.render(&Mix::default(), &mut buf, 2);
        assert!(buf.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn tracker_ignores_cuts() {
        let mut t = Tracker::default();
        assert_eq!(t.velocities(&[V3::default()], 0.1)[0], V3::default());
        assert!((t.velocities(&[v3(10.0, 0.0, 0.0)], 0.1)[0].x - 100.0).abs() < 1e-9);
        assert_eq!(t.velocities(&[v3(5000.0, 0.0, 0.0)], 0.1)[0], V3::default());
    }
}
