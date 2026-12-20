mod shaders;

use crate::config::{MultiMonitorMode, ScaleMode, TransitionDirection, TransitionType};
use crate::platform::DesktopLayout;
use bytemuck::{Pod, Zeroable};
use rand::Rng;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum FrameUpload<'a> {
    Rgba {
        width: u32,
        height: u32,
        data: &'a [u8],
    },
    Nv12 {
        width: u32,
        height: u32,
        y_plane: &'a [u8],
        uv_plane: &'a [u8],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerFormat {
    Rgba,
    Nv12,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    viewport_size: [f32; 2],
    prev_size: [f32; 2],
    curr_size: [f32; 2],
    progress: f32,
    transition_type: u32,
    transition_dir: u32,
    scale_mode: u32,
    prev_format: u32,
    curr_format: u32,
    surface_is_srgb: u32,
    _pad: u32,
}

struct GpuLayer {
    format: LayerFormat,
    width: u32,
    height: u32,
    y_tex: wgpu::Texture,
    y_view: wgpu::TextureView,
    uv_tex: Option<wgpu::Texture>,
    uv_view: Option<wgpu::TextureView>,
}

struct TransitionState {
    started: Instant,
    duration: Duration,
    kind: u32,
    direction: u32,
}

#[derive(Default)]
struct SlotGpu {
    prev: Option<GpuLayer>,
    curr: Option<GpuLayer>,
    transition: Option<TransitionState>,
    generation: u64,
}

struct MonitorPassResources {
    uniform_buffer: wgpu::Buffer,
    bind_group: Option<wgpu::BindGroup>,
    bound_slot_key: String,
    bound_generation: u64,
}

pub struct Renderer {
    _instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface_config: wgpu::SurfaceConfiguration,
    surface_is_srgb: bool,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<u32, wgpu::RenderPipeline>,
    pipeline_lru: Vec<u32>,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy_view: wgpu::TextureView,
    slots: HashMap<String, SlotGpu>,
    monitor_passes: Vec<MonitorPassResources>,
    dirty: bool,
}

impl Renderer {
    pub fn new(window: Arc<winit::window::Window>, width: u32, height: u32) -> Result<Self, String> {
        #[cfg(target_os = "windows")]
        let backend_order = [wgpu::Backends::DX12, wgpu::Backends::GL, wgpu::Backends::VULKAN];
        #[cfg(target_os = "macos")]
        let backend_order = [wgpu::Backends::METAL];
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let backend_order = [wgpu::Backends::VULKAN, wgpu::Backends::GL];

        let mut chosen: Option<(wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter)> = None;
        for backends in backend_order {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                flags: wgpu::InstanceFlags::empty(),
                ..Default::default()
            });
            let Ok(surface) = instance.create_surface(Arc::clone(&window)) else {
                continue;
            };
            if let Some(adapter) =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                }))
            {
                chosen = Some((instance, surface, adapter));
                break;
            }
        }

        let (instance, surface, adapter) =
            chosen.ok_or_else(|| "No compatible GPU adapter found".to_string())?;

        log::info!("wgpu adapter selected: {:?}", adapter.get_info());

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("vellum-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("Failed to request GPU device: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let surface_is_srgb = format.is_srgb();

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes[0]
        };

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &surface_config);

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vellum-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_layout_entry(2),
                tex_layout_entry(3),
                tex_layout_entry(4),
                tex_layout_entry(5),
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vellum-pipeline-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let mut pipelines = HashMap::new();
        // Pre-compile only the ultra-tiny idle/static shader (kind = 0) for instant startup.
        pipelines.insert(0, build_pipeline(&device, &pipeline_layout, format, 0));

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vellum-linear-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vellum-dummy-1x1"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &dummy_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0u8, 0, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let dummy_view = dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            _instance: instance,
            surface,
            device,
            queue,
            surface_config,
            surface_is_srgb,
            pipeline_layout,
            pipelines,
            pipeline_lru: Vec::new(),
            bind_group_layout,
            sampler,
            dummy_view,
            slots: HashMap::new(),
            monitor_passes: Vec::new(),
            dirty: true,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.surface_config.width == w && self.surface_config.height == h {
            return;
        }
        self.surface_config.width = w;
        self.surface_config.height = h;
        self.surface.configure(&self.device, &self.surface_config);
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn has_active_transition(&self) -> bool {
        self.slots.values().any(|s| s.transition.is_some())
    }

    pub fn needs_render(&self) -> bool {
        self.dirty || self.has_active_transition()
    }

    /// Ask wgpu to finalize completed GPU work and release dropped textures/staging buffers.
    pub fn poll_and_reclaim(&self) {
        self.device.poll(wgpu::Maintain::Poll);
    }

    /// Begin transitioning a slot to a new wallpaper. Moves current texture into `prev`
    /// (freezing the last frame if previous wallpaper was a video) and prepares the transition timer.
    pub fn begin_transition(
        &mut self,
        slot_id: &str,
        transition: TransitionType,
        direction: TransitionDirection,
        duration_ms: u32,
    ) {
        let slot = self.slots.entry(slot_id.to_string()).or_default();
        let had_curr = slot.curr.is_some();

        if transition == TransitionType::None || !had_curr {
            slot.prev = None;
            slot.transition = None;
        } else {
            // Move current layer into prev so it stays frozen as the outgoing image during transition
            slot.prev = slot.curr.take();
            let resolved_kind = resolve_transition_kind(transition);
            let resolved_dir = resolve_transition_dir(direction);
            slot.transition = Some(TransitionState {
                started: Instant::now(),
                duration: Duration::from_millis(duration_ms.clamp(300, 2000) as u64),
                kind: resolved_kind,
                direction: resolved_dir,
            });
        }
        slot.generation = slot.generation.wrapping_add(1);
        self.dirty = true;
    }

    /// Upload a new frame (static image, animated frame, or NV12 video frame) into `curr` of `slot_id`.
    /// Reuses existing GPU texture allocations whenever dimensions and format match.
    pub fn upload_frame(&mut self, slot_id: &str, frame: FrameUpload<'_>) {
        let slot = self.slots.entry(slot_id.to_string()).or_default();
        match frame {
            FrameUpload::Rgba {
                width,
                height,
                data,
            } => {
                let w = width.max(1);
                let h = height.max(1);
                let expected = (w as usize) * (h as usize) * 4;
                if data.len() < expected {
                    return;
                }
                let reuse = slot.curr.as_ref().is_some_and(|l| {
                    l.format == LayerFormat::Rgba && l.width == w && l.height == h
                });
                if !reuse {
                    let y_tex = create_2d_texture(&self.device, w, h, wgpu::TextureFormat::Rgba8Unorm);
                    let y_view = y_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    slot.curr = Some(GpuLayer {
                        format: LayerFormat::Rgba,
                        width: w,
                        height: h,
                        y_tex,
                        y_view,
                        uv_tex: None,
                        uv_view: None,
                    });
                    slot.generation = slot.generation.wrapping_add(1);
                }
                if let Some(layer) = &slot.curr {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &layer.y_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &data[..expected],
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(w * 4),
                            rows_per_image: Some(h),
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
            FrameUpload::Nv12 {
                width,
                height,
                y_plane,
                uv_plane,
            } => {
                let w = (width & !1).max(2);
                let h = (height & !1).max(2);
                let y_expected = (w as usize) * (h as usize);
                let uv_w = w / 2;
                let uv_h = h / 2;
                let uv_expected = (uv_w as usize) * (uv_h as usize) * 2;
                if y_plane.len() < y_expected || uv_plane.len() < uv_expected {
                    return;
                }
                let reuse = slot.curr.as_ref().is_some_and(|l| {
                    l.format == LayerFormat::Nv12 && l.width == w && l.height == h
                });
                if !reuse {
                    let y_tex = create_2d_texture(&self.device, w, h, wgpu::TextureFormat::R8Unorm);
                    let y_view = y_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    let uv_tex =
                        create_2d_texture(&self.device, uv_w, uv_h, wgpu::TextureFormat::Rg8Unorm);
                    let uv_view = uv_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    slot.curr = Some(GpuLayer {
                        format: LayerFormat::Nv12,
                        width: w,
                        height: h,
                        y_tex,
                        y_view,
                        uv_tex: Some(uv_tex),
                        uv_view: Some(uv_view),
                    });
                    slot.generation = slot.generation.wrapping_add(1);
                }
                if let Some(layer) = &slot.curr {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &layer.y_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &y_plane[..y_expected],
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(w),
                            rows_per_image: Some(h),
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                    if let Some(uv_tex) = &layer.uv_tex {
                        self.queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: uv_tex,
                                mip_level: 0,
                                origin: wgpu::Origin3d::ZERO,
                                aspect: wgpu::TextureAspect::All,
                            },
                            &uv_plane[..uv_expected],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(uv_w * 2),
                                rows_per_image: Some(uv_h),
                            },
                            wgpu::Extent3d {
                                width: uv_w,
                                height: uv_h,
                                depth_or_array_layers: 1,
                            },
                        );
                    }
                }
            }
        }
        self.dirty = true;
    }

    pub fn clear_all_slots(&mut self) {
        self.slots.clear();
        for pass in &mut self.monitor_passes {
            pass.bind_group = None;
            pass.bound_slot_key.clear();
            pass.bound_generation = u64::MAX;
        }
        self.dirty = true;
    }

    fn ensure_pipeline(&mut self, pipe_kind: u32) {
        const MAX_CACHED_TRANSITION_PIPELINES: usize = 6;
        if pipe_kind != 0 {
            if let Some(pos) = self.pipeline_lru.iter().position(|&k| k == pipe_kind) {
                self.pipeline_lru.remove(pos);
            }
            self.pipeline_lru.push(pipe_kind);
        }
        if !self.pipelines.contains_key(&pipe_kind) {
            let p = build_pipeline(
                &self.device,
                &self.pipeline_layout,
                self.surface_config.format,
                pipe_kind,
            );
            self.pipelines.insert(pipe_kind, p);
        }
        while self.pipeline_lru.len() > MAX_CACHED_TRANSITION_PIPELINES {
            let evict = self.pipeline_lru.remove(0);
            if evict != 0 && evict != pipe_kind {
                self.pipelines.remove(&evict);
            }
        }
    }

    pub fn render(
        &mut self,
        layout: &DesktopLayout,
        monitor_mode: MultiMonitorMode,
        scale_mode: ScaleMode,
    ) {
        if self.surface_config.width == 0 || self.surface_config.height == 0 {
            return;
        }

        // Advance and retire completed transitions (freeing outgoing VRAM immediately).
        let now = Instant::now();
        for slot in self.slots.values_mut() {
            if let Some(tr) = &slot.transition {
                let elapsed = now.saturating_duration_since(tr.started);
                if elapsed >= tr.duration {
                    slot.transition = None;
                    slot.prev = None;
                    slot.generation = slot.generation.wrapping_add(1);
                }
            }
        }

        // Build viewport list for this frame
        let mut draw_items: Vec<(String, f32, f32, f32, f32)> = Vec::new();
        match monitor_mode {
            MultiMonitorMode::Span => {
                draw_items.push((
                    "__global__".to_string(),
                    0.0,
                    0.0,
                    self.surface_config.width as f32,
                    self.surface_config.height as f32,
                ));
            }
            MultiMonitorMode::Same => {
                for m in &layout.monitors {
                    draw_items.push((
                        "__global__".to_string(),
                        m.rel_x as f32,
                        m.rel_y as f32,
                        m.width as f32,
                        m.height as f32,
                    ));
                }
            }
            MultiMonitorMode::PerMonitor => {
                for m in &layout.monitors {
                    let key = if self.slots.contains_key(&m.id) {
                        m.id.clone()
                    } else {
                        "__global__".to_string()
                    };
                    draw_items.push((
                        key,
                        m.rel_x as f32,
                        m.rel_y as f32,
                        m.width as f32,
                        m.height as f32,
                    ));
                }
            }
        }

        // Ensure we have enough per-monitor uniform buffers
        while self.monitor_passes.len() < draw_items.len() {
            let uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vellum-uniform-buf"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.monitor_passes.push(MonitorPassResources {
                uniform_buffer,
                bind_group: None,
                bound_slot_key: String::new(),
                bound_generation: u64::MAX,
            });
        }

        // Ensure pipelines are compiled for every active transition kind this frame
        let mut draw_kinds: Vec<u32> = Vec::with_capacity(draw_items.len());

        // Prepare uniforms and bind groups
        for (idx, (slot_key, _, _, vw, vh)) in draw_items.iter().enumerate() {
            let slot = self.slots.get(slot_key);
            let (prev_size, prev_fmt, prev_y, prev_uv) = match slot.and_then(|s| s.prev.as_ref()) {
                Some(l) => (
                    [l.width as f32, l.height as f32],
                    match l.format {
                        LayerFormat::Rgba => 0u32,
                        LayerFormat::Nv12 => 1u32,
                    },
                    &l.y_view,
                    l.uv_view.as_ref().unwrap_or(&self.dummy_view),
                ),
                None => ([1.0, 1.0], 2u32, &self.dummy_view, &self.dummy_view),
            };
            let (curr_size, curr_fmt, curr_y, curr_uv) = match slot.and_then(|s| s.curr.as_ref()) {
                Some(l) => (
                    [l.width as f32, l.height as f32],
                    match l.format {
                        LayerFormat::Rgba => 0u32,
                        LayerFormat::Nv12 => 1u32,
                    },
                    &l.y_view,
                    l.uv_view.as_ref().unwrap_or(&self.dummy_view),
                ),
                None => ([1.0, 1.0], 2u32, &self.dummy_view, &self.dummy_view),
            };

            let (progress, tr_kind, tr_dir) = match slot.and_then(|s| s.transition.as_ref()) {
                Some(tr) => {
                    let secs = now.saturating_duration_since(tr.started).as_secs_f32();
                    let dur = tr.duration.as_secs_f32().max(0.001);
                    ((secs / dur).clamp(0.0, 1.0), tr.kind, tr.direction)
                }
                None => (1.0, 0u32, 0u32),
            };

            let pipe_kind = if progress >= 1.0 { 0 } else { tr_kind };
            draw_kinds.push(pipe_kind);

            let uniforms = Uniforms {
                viewport_size: [*vw, *vh],
                prev_size,
                curr_size,
                progress,
                transition_type: tr_kind,
                transition_dir: tr_dir,
                scale_mode: match scale_mode {
                    ScaleMode::Fill => 0,
                    ScaleMode::Fit => 1,
                    ScaleMode::Stretch => 2,
                    ScaleMode::Center => 3,
                },
                prev_format: prev_fmt,
                curr_format: curr_fmt,
                surface_is_srgb: if self.surface_is_srgb { 1 } else { 0 },
                _pad: 0,
            };

            let pass = &mut self.monitor_passes[idx];
            self.queue
                .write_buffer(&pass.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

            let gen = slot.map(|s| s.generation).unwrap_or(0);
            if pass.bind_group.is_none()
                || pass.bound_slot_key != *slot_key
                || pass.bound_generation != gen
            {
                pass.bind_group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("vellum-bg"),
                    layout: &self.bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: pass.uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(prev_y),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(prev_uv),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(curr_y),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(curr_uv),
                        },
                    ],
                }));
                pass.bound_slot_key = slot_key.clone();
                pass.bound_generation = gen;
            }
        }

        for &pipe_kind in &draw_kinds {
            self.ensure_pipeline(pipe_kind);
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.surface_config);
                return;
            }
            Err(wgpu::SurfaceError::Timeout) => return,
            Err(e) => {
                log::warn!("Surface acquire error: {e:?}");
                return;
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vellum-render-encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vellum-main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let surf_w = self.surface_config.width as f32;
            let surf_h = self.surface_config.height as f32;

            for (idx, (_, vx, vy, vw, vh)) in draw_items.iter().enumerate() {
                let cx = vx.clamp(0.0, surf_w);
                let cy = vy.clamp(0.0, surf_h);
                let cw = vw.min(surf_w - cx);
                let ch = vh.min(surf_h - cy);
                if cw < 1.0 || ch < 1.0 {
                    continue;
                }
                let kind = draw_kinds[idx];
                if let (Some(pipe), Some(bg)) =
                    (self.pipelines.get(&kind), &self.monitor_passes[idx].bind_group)
                {
                    rpass.set_pipeline(pipe);
                    rpass.set_viewport(cx, cy, cw, ch, 0.0, 1.0);
                    rpass.set_scissor_rect(cx as u32, cy as u32, cw as u32, ch as u32);
                    rpass.set_bind_group(0, bg, &[]);
                    rpass.draw(0..3, 0..1);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        self.dirty = false;
    }
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    kind: u32,
) -> wgpu::RenderPipeline {
    let source = shaders::build_transition_wgsl(kind);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vellum-transition-shader"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vellum-transition-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn tex_layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn create_2d_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vellum-layer-tex"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn resolve_transition_kind(t: TransitionType) -> u32 {
    let concrete = if t == TransitionType::Random {
        let mut rng = rand::rng();
        TransitionType::CONCRETE[rng.random_range(0..TransitionType::CONCRETE.len())]
    } else {
        t
    };
    match concrete {
        TransitionType::None => 0,
        TransitionType::Fade => 1,
        TransitionType::Slide => 2,
        TransitionType::Zoom => 3,
        TransitionType::CircleReveal => 4,
        TransitionType::Wipe => 5,
        TransitionType::Dissolve => 6,
        TransitionType::AngledWipe => 7,
        TransitionType::OuterShrink => 8,
        TransitionType::ClockWipe => 9,
        TransitionType::DiamondReveal => 10,
        TransitionType::SplitCurtain => 11,
        TransitionType::Blinds => 12,
        TransitionType::GridFlip => 13,
        TransitionType::Hexagonalize => 14,
        TransitionType::WaveWipe => 15,
        TransitionType::Ripple => 16,
        TransitionType::Swirl => 17,
        TransitionType::Morph => 18,
        TransitionType::Burn => 19,
        TransitionType::InkBleed => 20,
        TransitionType::LensBlur => 21,
        TransitionType::ZoomBlur => 22,
        TransitionType::CubeRotate => 23,
        TransitionType::PageCurl => 24,
        TransitionType::Doorway => 25,
        TransitionType::Pinwheel => 26,
        TransitionType::Glitch => 27,
        TransitionType::Pixelate => 28,
        TransitionType::DoomMelt => 29,
        TransitionType::Kaleidoscope => 30,
        TransitionType::Random => 1,
    }
}

fn resolve_transition_dir(d: TransitionDirection) -> u32 {
    let concrete = if d == TransitionDirection::Random {
        let mut rng = rand::rng();
        TransitionDirection::CONCRETE[rng.random_range(0..TransitionDirection::CONCRETE.len())]
    } else {
        d
    };
    match concrete {
        TransitionDirection::Left => 0,
        TransitionDirection::Right => 1,
        TransitionDirection::Up => 2,
        TransitionDirection::Down => 3,
        TransitionDirection::Random => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_30_wgsl_transition_shaders_compile_on_gpu() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            flags: wgpu::InstanceFlags::empty(),
            ..Default::default()
        });
        let Some(adapter) = pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
            },
        )) else {
            return;
        };
        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("vellum-test-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .expect("request device");

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_layout_entry(2),
                tex_layout_entry(3),
                tex_layout_entry(4),
                tex_layout_entry(5),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("test-pl"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        for kind in 0u32..=30u32 {
            let _pipe = build_pipeline(&device, &layout, wgpu::TextureFormat::Bgra8Unorm, kind);
        }
    }
}
