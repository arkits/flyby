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
pub const VOICE_FLOATS: usize = 12;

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

/// A cockpit warning sound (played on top of the mix, not positioned).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alarm {
    #[default]
    None,
    /// Ground proximity: a rising "whoop" twice a second.
    PullUp,
    /// Stall: a fast high beep.
    Stall,
}

/// Loudness of the alarm relative to the master volume.
pub const ALARM_GAIN: f32 = 0.22;

impl Alarm {
    /// The alarm's (frequency Hz, envelope 0..1) at time `t` (s) since it
    /// started; the web page schedules the same shapes.
    pub fn tone(self, t: f32) -> (f32, f32) {
        match self {
            Alarm::None => (0.0, 0.0),
            Alarm::PullUp => {
                // 0.35 s sweep 450 -> 1250 Hz, then 0.15 s of silence
                let p = t % 0.5;
                if p < 0.35 {
                    let x = p / 0.35;
                    (450.0 + 800.0 * x, (p / 0.01).min(1.0).min((0.35 - p) / 0.02))
                } else {
                    (1250.0, 0.0)
                }
            }
            Alarm::Stall => {
                // 0.09 s beeps at 1050 Hz, 0.16 s apart
                let p = t % 0.16;
                (
                    1050.0,
                    if p < 0.09 {
                        (p / 0.005).min(1.0).min((0.09 - p) / 0.01)
                    } else {
                        0.0
                    },
                )
            }
        }
    }

    fn code(self) -> f32 {
        match self {
            Alarm::None => 0.0,
            Alarm::PullUp => 1.0,
            Alarm::Stall => 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub voices: [Voice; VOICES],
    pub wind: Voice,
    pub master: f32,
    pub simulator: bool,
    pub alarm: Alarm,
    /// Changes (to a non-zero id) when an aircraft crashes: one boom.
    pub boom: u32,
}

impl Mix {
    /// `[master, then wind and the voices, 12 floats each]` for the page's
    /// WebAudio graph: gain, pan, then the [`Bands`] (rumble Hz and level,
    /// roar Hz and level, air Hz and level) and the [`Tones`] (whine Hz and
    /// level, fan Hz and level).  The page only applies them, so both hosts
    /// share one sound design.  Then the [`Alarm`] (0 none, 1 pull up,
    /// 2 stall) and the crash `boom` id.
    pub fn to_array(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(2 + VOICE_FLOATS * (VOICES + 1));
        out.push(self.master);
        for (i, v) in std::iter::once(&self.wind).chain(self.voices.iter()).enumerate() {
            let b = v.bands(i == 0);
            let t = v.tones(self.simulator);
            out.extend_from_slice(&[
                v.gain,
                v.pan,
                b.rumble_hz,
                b.rumble,
                b.body_hz,
                b.body,
                b.air_hz,
                b.air,
                t.whine_hz,
                t.whine,
                t.fan_hz,
                t.fan,
            ]);
        }
        out.push(self.alarm.code());
        out.push(self.boom as f32);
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
    /// Core speed as a fraction of idle: 0 shut down (silent), rising
    /// through an engine start, 1 running (`fdm::EngineState::core`).
    pub core: f64,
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
    // below idle (an engine start) the tones sit lower than idle's and
    // the roar fades out with the core
    let core = e.core.clamp(0.0, 1.0);
    let rpm = if core < 1.0 {
        -0.22 * (1.0 - core)
    } else {
        e.power.clamp(0.0, 1.0)
    };
    let loud = (0.35 + 0.65 * rpm.max(0.0)) * core * libm::sqrt(core);
    // the starter's whine carries over the quiet roar
    let spin = 1.0 + 1.8 * (1.0 - core);
    if e.inside {
        return Voice {
            gain: (0.22 * loud) as f32,
            pitch: 1.0,
            pan: 0.0,
            cutoff: (350.0 + 540.0 * rpm) as f32,
            whine: (0.5 * spin) as f32,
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
        whine: (whine * spin) as f32,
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

/// The noise spectrum of a voice: three bands cut from one white-noise
/// source.  A jet is mostly low rumble and mid-range roar falling away
/// towards the highs; the top band ("air", the crackle of a close pass) is
/// kept well down and its cutoff falls with distance.  The web page builds
/// the same bands with biquads (`web/flyby2.js`), so both hosts sound alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bands {
    /// Low-pass rumble: centre (Hz) and level.
    pub rumble_hz: f32,
    pub rumble: f32,
    /// Resonant low-pass roar (Q 1.2): a hump at this frequency (Hz), then
    /// falling 12 dB an octave; and its level.
    pub body_hz: f32,
    pub body: f32,
    /// 4-pole low-pass top band: cutoff (Hz) and level.
    pub air_hz: f32,
    pub air: f32,
}

/// Band levels: chosen so that, measured on white noise at 48 kHz, a jet
/// close by at full power has its energy mostly below 1 kHz and less than
/// a tenth above 4 kHz (see `synth_is_not_hiss`).
const RUMBLE: f32 = 11.0;
const BODY: f32 = 4.0;
const AIR: f32 = 0.8;

/// The tonal part of an engine voice: the compressor whine and (in the
/// simulator) the fan, both sines with a 0.3 second harmonic.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tones {
    pub whine_hz: f32,
    pub whine: f32,
    pub fan_hz: f32,
    pub fan: f32,
}

impl Voice {
    /// Whine and fan: they follow spool and Doppler (wind has none).
    pub fn tones(&self, sim: bool) -> Tones {
        if self.whine <= 0.0 {
            return Tones::default();
        }
        let (rpm, p) = (self.rpm, self.pitch);
        Tones {
            whine_hz: if sim {
                490.0 + 1780.0 * rpm
            } else {
                600.0 + 2400.0 * rpm
            } * p,
            whine: self.whine * if sim { 0.09 } else { 0.12 },
            // fan and compressor turn at different rates
            fan_hz: (78.0 + 144.0 * rpm) * p,
            fan: if sim { 0.038 + 0.055 * rpm } else { 0.0 },
        }
    }

    /// The noise bands of an engine voice (`wind` = the listener's wind).
    pub fn bands(&self, wind: bool) -> Bands {
        let p = self.pitch;
        if wind {
            // rushing air: a soft broadband whoosh that brightens with speed
            return Bands {
                rumble_hz: 45.0,
                rumble: RUMBLE * 0.35,
                body_hz: (self.cutoff * 0.12).clamp(60.0, 700.0),
                body: BODY * 1.1,
                air_hz: (self.cutoff * 0.7).clamp(150.0, 3500.0),
                air: AIR * 1.2,
            };
        }
        let rpm = self.rpm;
        Bands {
            rumble_hz: (55.0 + 65.0 * rpm) * p,
            rumble: RUMBLE * (0.85 + 0.3 * rpm),
            // air absorption also pulls the roar down for distant jets
            body_hz: (260.0 + 480.0 * rpm).min(self.cutoff * 0.35).max(70.0) * p,
            body: BODY * (0.6 + 0.6 * rpm),
            air_hz: self.cutoff.min(6000.0) * p,
            air: AIR,
        }
    }
}

/// Coefficients of a state-variable filter (Simper's trapezoidal SVF):
/// stable while its frequency glides, unlike the naive one-pole.
#[derive(Clone, Copy, Default)]
struct SvfCoef {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl SvfCoef {
    fn new(hz: f32, q: f32, rate: f32) -> SvfCoef {
        let g = libm::tanf(std::f32::consts::PI * hz.clamp(10.0, rate * 0.45) / rate);
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        SvfCoef {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            k,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// One sample: (low-pass, band-pass normalised to unity peak).
    #[inline]
    fn tick(&mut self, c: &SvfCoef, x: f32) -> (f32, f32) {
        let v3 = x - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, c.k * v1)
    }
}

/// A software synthesiser for [`Mix`] (the native back end).  Parameters
/// glide towards each new mix, so frame-rate updates do not click.
pub struct Synth {
    rate: f32,
    cur: Mix,
    state: [VoiceState; VOICES + 1],
    seed: u32,
    /// The alarm sounding, its time since it started and its phase.
    alarm: Alarm,
    alarm_t: f32,
    alarm_phase: f32,
    /// The crash boom: the last id heard, seconds since it went off, its
    /// filter and thump phase.
    boom: u32,
    boom_t: f32,
    boom_lp: Svf,
    boom_phase: f32,
}

/// Loudness of a crash relative to the master volume.
pub const BOOM_GAIN: f32 = 0.9;
/// How long a crash's boom and rumble last (s).
pub const BOOM_SECONDS: f32 = 5.0;

/// The boom's low-pass cutoff (Hz) and level `t` seconds after a crash:
/// a sharp crack sweeping down into a long rumble.  (The page's WebAudio
/// boom follows the same curves.)
pub fn boom_shape(t: f32) -> (f32, f32) {
    let cutoff = 110.0 + 2600.0 * libm::expf(-t * 3.0);
    let attack = (t / 0.006).min(1.0);
    let level = attack * (0.85 * libm::expf(-t / 0.45) + 0.3 * libm::expf(-t / 1.8));
    (cutoff, if t < BOOM_SECONDS { level } else { 0.0 })
}

#[derive(Clone, Copy, Default)]
struct VoiceState {
    rumble: Svf,
    body: Svf,
    air1: Svf,
    air2: Svf,
    phase: f32,
    fan: f32,
}

/// Q of the roar's low-pass (a gentle hump at its corner).
const BODY_Q: f32 = 1.2;
/// Butterworth Q of a 4-pole low-pass as two 2-pole stages.
const AIR_Q: [f32; 2] = [0.541, 1.307];

impl Synth {
    pub fn new(rate: f32) -> Synth {
        Synth {
            rate,
            cur: Mix::default(),
            state: [VoiceState::default(); VOICES + 1],
            seed: 0x2545_f491,
            alarm: Alarm::None,
            alarm_t: 0.0,
            alarm_phase: 0.0,
            boom: 0,
            boom_t: BOOM_SECONDS,
            boom_lp: Svf::default(),
            boom_phase: 0.0,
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
        let rate = self.rate;
        let sim = target.simulator;
        if target.alarm != self.alarm {
            self.alarm = target.alarm;
            self.alarm_t = 0.0;
        }
        if target.boom != self.boom {
            self.boom = target.boom;
            if target.boom != 0 {
                self.boom_t = 0.0;
                self.boom_lp = Svf::default();
            }
        }
        let mut f = 0;
        while f < frames {
            let n = STEP.min(frames - f);
            glide(&mut self.cur, target, k);
            let cur = self.cur;
            let master = cur.master;
            // filter coefficients per step (the parameters glide per step)
            let mut coefs = [[SvfCoef::default(); 4]; VOICES + 1];
            let mut bands = [None; VOICES + 1];
            let mut tones = [Tones::default(); VOICES + 1];
            for (vi, v) in std::iter::once(&cur.wind).chain(cur.voices.iter()).enumerate() {
                if v.gain <= 1e-5 {
                    continue;
                }
                let b = v.bands(vi == 0);
                coefs[vi] = [
                    SvfCoef::new(b.rumble_hz, 0.707, rate),
                    SvfCoef::new(b.body_hz, BODY_Q, rate),
                    SvfCoef::new(b.air_hz, AIR_Q[0], rate),
                    SvfCoef::new(b.air_hz, AIR_Q[1], rate),
                ];
                bands[vi] = Some(b);
                tones[vi] = v.tones(sim);
            }
            let boom_coef = SvfCoef::new(boom_shape(self.boom_t).0, 0.9, rate);
            for i in 0..n {
                let (mut l, mut r) = (0.0f32, 0.0f32);
                if self.boom_t < BOOM_SECONDS {
                    let (_, level) = boom_shape(self.boom_t);
                    let wn = self.noise();
                    let crack = self.boom_lp.tick(&boom_coef, wn).0;
                    // a low thump under the crack
                    self.boom_phase = (self.boom_phase + (38.0 + 30.0 * libm::expf(-self.boom_t * 8.0)) / rate).fract();
                    let thump = libm::sinf(two_pi * self.boom_phase) * libm::expf(-self.boom_t / 0.35);
                    let b = (crack * 2.2 * level + thump * 0.8) * BOOM_GAIN;
                    l += b;
                    r += b;
                    self.boom_t += 1.0 / rate;
                }
                for (vi, v) in std::iter::once(&cur.wind).chain(cur.voices.iter()).enumerate() {
                    let Some(b) = bands[vi] else { continue };
                    let wn = self.noise();
                    let c = &coefs[vi];
                    let st = &mut self.state[vi];
                    let rumble = st.rumble.tick(&c[0], wn).0;
                    let body = st.body.tick(&c[1], wn).0;
                    let air = st.air2.tick(&c[3], st.air1.tick(&c[2], wn).0).0;
                    let mut s = rumble * b.rumble + body * b.body + air * b.air;
                    let t = &tones[vi];
                    if t.fan > 0.0 {
                        st.fan = (st.fan + t.fan_hz / rate).fract();
                        let fan = libm::sinf(two_pi * st.fan) + 0.3 * libm::sinf(2.0 * two_pi * st.fan);
                        s += fan * t.fan;
                    }
                    if t.whine > 0.0 {
                        st.phase = (st.phase + t.whine_hz / rate).fract();
                        let w = libm::sinf(two_pi * st.phase) + 0.3 * libm::sinf(2.0 * two_pi * st.phase);
                        s += w * t.whine;
                    }
                    s *= v.gain;
                    let p = (v.pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
                    l += s * libm::sqrtf(1.0 - p);
                    r += s * libm::sqrtf(p);
                }
                if self.alarm != Alarm::None {
                    let (hz, env) = self.alarm.tone(self.alarm_t);
                    self.alarm_t += 1.0 / rate;
                    self.alarm_phase = (self.alarm_phase + hz / rate).fract();
                    // a buzzy square-ish tone (odd harmonics)
                    let ph = two_pi * self.alarm_phase;
                    let a = libm::sinf(ph) + libm::sinf(3.0 * ph) / 3.0 + libm::sinf(5.0 * ph) / 5.0;
                    let a = a * env * ALARM_GAIN;
                    l += a;
                    r += a;
                }
                let l = soft_clip(l * master);
                let r = soft_clip(r * master);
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

/// Linear up to 0.6, then a smooth knee into 1 (a bare `tanh` already
/// bends quiet noise and adds fizz).
fn soft_clip(x: f32) -> f32 {
    const T: f32 = 0.6;
    let a = x.abs();
    if a <= T {
        x
    } else {
        x.signum() * (T + (1.0 - T) * libm::tanhf((a - T) / (1.0 - T)))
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
            core: 1.0,
            inside: false,
        }
    }

    #[test]
    fn a_shut_down_engine_is_silent_and_a_start_whines_up() {
        let at = |core: f64| {
            let e = Emitter {
                core,
                power: 0.0,
                ..jet(v3(0.0, 0.0, 30.0), v3(0.0, 0.0, 1.0))
            };
            mix(&ear(), &[e], 1.0, true).voices[0]
        };
        assert_eq!(at(0.0).gain, 0.0);
        let (half, idle) = (at(0.5), at(1.0));
        assert!(half.gain > 0.0 && half.gain < idle.gain);
        assert!(half.rpm < idle.rpm, "below idle on the way up");
        assert!(half.whine > idle.whine, "the starter whine carries");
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
        let a = full.to_array();
        assert_eq!(a.len(), 3 + VOICE_FLOATS * (VOICES + 1));
        let classic = mix(&ear(), &[engine], 1.0, false);
        // the fan level (the last float of the first aircraft voice) is simulator-only
        let fan = |m: &Mix| m.to_array()[1 + 2 * VOICE_FLOATS - 1];
        assert!(fan(&full) > 0.0 && fan(&classic) == 0.0);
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

    /// (rms, share of energy above 1 kHz, share above 4 kHz) of one
    /// second of `m` at 48 kHz (left channel).
    fn spectrum(m: &Mix) -> (f32, f32, f32) {
        let rate = 48000.0;
        let mut s = Synth::new(rate);
        let mut buf = vec![0.0f32; 96000];
        s.render(m, &mut buf, 2); // settle the glide
        s.render(m, &mut buf, 2);
        let x: Vec<f32> = buf.iter().step_by(2).copied().collect();
        let hp = |hz: f32| {
            let c = SvfCoef::new(hz, 0.707, rate);
            let mut f = Svf::default();
            let e: f32 = x
                .iter()
                .map(|&v| {
                    let (lo, bp) = f.tick(&c, v);
                    let h = v - bp - lo;
                    h * h
                })
                .sum();
            e
        };
        let total: f32 = x.iter().map(|v| v * v).sum();
        (
            libm::sqrtf(total / x.len() as f32),
            hp(1000.0) / total,
            hp(4000.0) / total,
        )
    }

    #[test]
    fn synth_is_not_hiss() {
        let near = jet(v3(40.0, 0.0, 60.0), v3(0.0, 0.0, -150.0));
        let far = jet(v3(400.0, 0.0, 1500.0), v3(0.0, 0.0, -150.0));
        let mut fast = ear();
        fast.vel = v3(0.0, 0.0, 250.0);
        // (name, mix, rms range, most energy allowed above 1 kHz / 4 kHz)
        for (name, m, rms_lo, rms_hi, max1, max4) in [
            ("near sim", mix(&ear(), &[near], 1.0, true), 0.06, 0.3, 0.35, 0.08),
            ("near classic", mix(&ear(), &[near], 1.0, false), 0.06, 0.3, 0.35, 0.08),
            ("far sim", mix(&ear(), &[far], 1.0, true), 0.002, 0.05, 0.35, 0.05),
            ("wind", mix(&fast, &[], 1.0, true), 0.04, 0.25, 0.2, 0.03),
        ] {
            let (rms, hi1, hi4) = spectrum(&m);
            assert!(
                (rms_lo..rms_hi).contains(&rms) && hi1 < max1 && hi4 < max4,
                "{name}: rms {rms:.3}, {:.0}% above 1 kHz, {:.1}% above 4 kHz",
                hi1 * 100.0,
                hi4 * 100.0
            );
        }
        // White noise, for scale, puts ~83% above 4 kHz; the old synth's
        // one-pole filter let a close jet through nearly unfiltered.
    }

    #[test]
    fn tracker_ignores_cuts() {
        let mut t = Tracker::default();
        assert_eq!(t.velocities(&[V3::default()], 0.1)[0], V3::default());
        assert!((t.velocities(&[v3(10.0, 0.0, 0.0)], 0.1)[0].x - 100.0).abs() < 1e-9);
        assert_eq!(t.velocities(&[v3(5000.0, 0.0, 0.0)], 0.1)[0], V3::default());
    }

    #[test]
    fn alarm_sounds_on_top_of_the_mix() {
        let quiet = Mix {
            master: 1.0,
            ..Mix::default()
        };
        let loud = |m: &Mix| {
            let mut syn = Synth::new(48000.0);
            let mut out = vec![0.0f32; 2 * 24000];
            syn.render(m, &mut out, 2);
            out.iter().fold(0.0f32, |a, x| a.max(x.abs()))
        };
        assert_eq!(loud(&quiet), 0.0);
        for alarm in [Alarm::PullUp, Alarm::Stall] {
            let m = Mix { alarm, ..quiet };
            assert!(loud(&m) > 0.1, "{alarm:?}");
            let a = m.to_array();
            assert_eq!(a[a.len() - 2], alarm.code());
        }
        // a crash booms once
        let m = Mix { boom: 7, ..quiet };
        assert!(loud(&m) > 0.3);
        assert_eq!(m.to_array().last(), Some(&7.0));
        // the pull-up whoop rises and pauses
        assert!(Alarm::PullUp.tone(0.3).0 > Alarm::PullUp.tone(0.05).0);
        assert_eq!(Alarm::PullUp.tone(0.45).1, 0.0);
    }
}
