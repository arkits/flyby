//! Native audio output: [`Synth`] on the default `cpal` output device.

use super::{Mix, Synth};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::{Arc, Mutex};

pub struct Output {
    shared: Arc<Mutex<Mix>>,
    _stream: cpal::Stream,
}

impl Output {
    /// Open the default output device (None without one).
    pub fn start() -> Option<Output> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let shared = Arc::new(Mutex::new(Mix::default()));
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, shared.clone()),
            SampleFormat::I16 => build::<i16>(&device, config, shared.clone()),
            SampleFormat::U16 => build::<u16>(&device, config, shared.clone()),
            SampleFormat::I32 => build::<i32>(&device, config, shared.clone()),
            _ => None,
        }?;
        stream.play().ok()?;
        Some(Output {
            shared,
            _stream: stream,
        })
    }

    /// The mix to glide towards.
    pub fn set(&self, mix: &Mix) {
        if let Ok(mut m) = self.shared.lock() {
            *m = *mix;
        }
    }
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, shared: Arc<Mutex<Mix>>) -> Option<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut synth = Synth::new(config.sample_rate as f32);
    let mut buf: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let target = shared.lock().map(|m| *m).unwrap_or_default();
                buf.resize(data.len(), 0.0);
                synth.render(&target, &mut buf, channels);
                for (o, s) in data.iter_mut().zip(&buf) {
                    *o = T::from_sample(*s);
                }
            },
            |err| eprintln!("audio: {err}"),
            None,
        )
        .ok()
}
