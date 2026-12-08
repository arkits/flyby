//! Growable per-frame vertex buffers.

/// A vertex buffer that grows as needed.
pub(super) struct Dyn {
    pub(super) buf: wgpu::Buffer,
    pub(super) cap: u64,
    pub(super) usage_label: &'static str,
}

impl Dyn {
    pub(super) fn new(device: &wgpu::Device, label: &'static str) -> Self {
        let cap = 64 * 1024;
        Dyn {
            buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            cap,
            usage_label: label,
        }
    }

    pub(super) fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        let need = (data.len() as u64).max(4).next_multiple_of(4);
        if need > self.cap {
            self.cap = need.next_power_of_two();
            self.buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.usage_label),
                size: self.cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !data.is_empty() {
            if !data.len().is_multiple_of(4) {
                let mut padded = data.to_vec();
                padded.resize(need as usize, 0);
                queue.write_buffer(&self.buf, 0, &padded);
            } else {
                queue.write_buffer(&self.buf, 0, data);
            }
        }
    }
}
