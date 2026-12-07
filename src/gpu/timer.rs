//! GPU pass timing with timestamp queries, for `--bench` profiling
//! (`FLYBY_GPU_TIMING=1`).  Each render pass gets a begin/end timestamp;
//! results are read back a few frames late through a ring of buffers and
//! averaged per pass name.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const MAX_PASSES: u32 = 16;
const RING: usize = 4;

struct Slot {
    buf: wgpu::Buffer,
    /// Pass names in the order they were timed (None = free).
    names: Option<Vec<&'static str>>,
    ready: Arc<AtomicBool>,
    mapping: bool,
}

pub struct GpuTimer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    ring: Vec<Slot>,
    period_ns: f64,
    frame: Vec<&'static str>,
    /// Per pass name: total ms, samples.
    totals: Vec<(&'static str, f64, u64)>,
    frames: u64,
}

impl GpuTimer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let size = MAX_PASSES as u64 * 2 * 8;
        GpuTimer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("timer"),
                ty: wgpu::QueryType::Timestamp,
                count: MAX_PASSES * 2,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("timer resolve"),
                size,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            ring: (0..RING)
                .map(|_| Slot {
                    buf: device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("timer readback"),
                        size,
                        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    names: None,
                    ready: Arc::new(AtomicBool::new(false)),
                    mapping: false,
                })
                .collect(),
            period_ns: queue.get_timestamp_period() as f64,
            frame: Vec::new(),
            totals: Vec::new(),
            frames: 0,
        }
    }

    /// Timestamp writes for the next pass (None once the set is full).
    pub fn pass(&mut self, name: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let i = self.frame.len() as u32;
        if i >= MAX_PASSES {
            return None;
        }
        self.frame.push(name);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(2 * i),
            end_of_pass_write_index: Some(2 * i + 1),
        })
    }

    /// Collect finished readbacks; call once per frame before encoding.
    pub fn collect(&mut self, device: &wgpu::Device) {
        let _ = device.poll(wgpu::PollType::Poll);
        for slot in &mut self.ring {
            if slot.names.is_none() || !slot.ready.load(Ordering::Acquire) {
                continue;
            }
            let names = slot.names.take().unwrap();
            {
                let Ok(data) = slot.buf.slice(..).get_mapped_range() else {
                    continue;
                };
                let ticks: &[u64] = bytemuck::cast_slice(&data);
                for (i, name) in names.iter().enumerate() {
                    let (a, b) = (ticks[2 * i], ticks[2 * i + 1]);
                    let ms = b.saturating_sub(a) as f64 * self.period_ns / 1e6;
                    match self.totals.iter_mut().find(|t| t.0 == *name) {
                        Some(t) => {
                            t.1 += ms;
                            t.2 += 1;
                        }
                        None => self.totals.push((name, ms, 1)),
                    }
                }
                self.frames += 1;
            }
            slot.buf.unmap();
            slot.mapping = false;
            slot.ready.store(false, Ordering::Release);
        }
    }

    /// Resolve this frame's timestamps (if a readback buffer is free).
    pub fn finish(&mut self, enc: &mut wgpu::CommandEncoder) {
        let names = std::mem::take(&mut self.frame);
        if names.is_empty() {
            return;
        }
        let Some(slot) = self.ring.iter_mut().find(|s| s.names.is_none()) else {
            return;
        };
        let n = names.len() as u32 * 2;
        enc.resolve_query_set(&self.set, 0..n, &self.resolve, 0);
        enc.copy_buffer_to_buffer(&self.resolve, 0, &slot.buf, 0, n as u64 * 8);
        slot.names = Some(names);
    }

    /// Map the buffer `finish` filled; call after the submit.
    pub fn after_submit(&mut self) {
        for slot in &mut self.ring {
            // map each pending slot once
            if slot.names.is_some() && !slot.mapping {
                slot.mapping = true;
                let ready = slot.ready.clone();
                slot.buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    if r.is_ok() {
                        ready.store(true, Ordering::Release);
                    }
                });
            }
        }
    }

    /// Average GPU ms per pass, in first-seen order.
    pub fn report(&self) -> String {
        let mut s = format!("gpu passes ({} frames):", self.frames);
        let mut total = 0.0;
        for (name, sum, n) in &self.totals {
            let avg = sum / *n as f64;
            total += avg;
            s += &format!(" {name} {avg:.3}");
        }
        s += &format!("; sum {total:.3} ms");
        s
    }
}
