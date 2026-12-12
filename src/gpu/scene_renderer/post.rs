//! The post-processing chain after the scene passes: depth of field,
//! bloom, motion blur and the final composite into the target.

use super::*;

impl SceneRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn post_process(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        scene: &Scene,
        post: &PostUniform,
        timer: &mut Option<crate::gpu::timer::GpuTimer>,
    ) {
        let t = self.targets.as_ref().unwrap();
        let mut u = crate::gpu::BlitUniform::new(self.srgb, true, Some(post), size.1, false);
        // motion blur reprojects through the previous frame's camera; a cut
        // (or the first frame) has none
        let eye = scene.eye;
        let prev = match self.prev_camera {
            Some((vp, pe)) if (0..3).map(|i| (eye[i] - pe[i]).powi(2)).sum::<f32>() < 400.0 * 400.0 => vp,
            _ => scene.view_proj,
        };
        u.eye = [eye[0], eye[1], eye[2], 1.0];
        u.inv_view_proj = scene.inv_view_proj;
        u.prev_view_proj = prev;
        self.prev_camera = Some((scene.view_proj, eye));
        queue.write_buffer(&self.post_uniform, 0, bytemuck::bytes_of(&u));
        if post.dof_focus > 0.0 || post.bloom > 0.0 {
            let fullscreen = |enc: &mut wgpu::CommandEncoder,
                              timestamp_writes: Option<wgpu::RenderPassTimestampWrites>,
                              label: &str,
                              targets: &[&wgpu::TextureView],
                              pipe: &wgpu::RenderPipeline,
                              bind: &wgpu::BindGroup| {
                let atts: Vec<Option<wgpu::RenderPassColorAttachment>> = targets
                    .iter()
                    .map(|v| {
                        Some(wgpu::RenderPassColorAttachment {
                            view: v,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })
                    })
                    .collect();
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &atts,
                    timestamp_writes,
                    ..Default::default()
                });
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            };
            fullscreen(
                enc,
                timer.as_mut().and_then(|t| t.pass("prep")),
                "post prep",
                &[&t.half],
                &self.post_prep,
                &t.prep_bind,
            );
            if post.dof_focus > 0.0 {
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("tile")),
                    "post tile",
                    &[&t.tiles],
                    &self.post_tile,
                    &t.tile_bind,
                );
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("dilate")),
                    "post dilate",
                    &[&t.tiles_dilated],
                    &self.post_dilate,
                    &t.dilate_bind,
                );
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("dof")),
                    "post dof",
                    &[&t.half_dof],
                    &self.post_fx,
                    &t.fx_bind,
                );
            }
            if post.bloom > 0.0 {
                fullscreen(
                    enc,
                    timer.as_mut().and_then(|t| t.pass("bloom")),
                    "post bloom",
                    &[&t.bloom],
                    &self.post_bloom,
                    &t.bloom_bind,
                );
            }
        }
        self.composite(enc, target, timer);
    }

    pub(super) fn composite(
        &self,
        enc: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        timer: &mut Option<crate::gpu::timer::GpuTimer>,
    ) {
        let t = self.targets.as_ref().unwrap();
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post"),
            timestamp_writes: timer.as_mut().and_then(|t| t.pass("final")),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.post);
        pass.set_bind_group(0, &t.post_bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
