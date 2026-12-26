//! wgpu 렌더러: 장면 셰이더를 1/N 해상도 텍스처에 그리고, 화면 크기로 부드럽게 확대한다.

use std::ptr::NonNull;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub time: f32,
    pub intensity: f32,
    pub aspect: f32,
    pub alert: f32,
    /// How many agents are in `agents`
    pub n: f32,
    /// Height of the low-resolution scene texture in pixels (for anti-aliasing)
    pub res_y: f32,
    pub _pad: [f32; 2],
    /// Per-agent state: 1 idle, 2 working, 3 done, 4 blocked (up to 16)
    pub agents: [f32; 16],
}

pub struct Gpu {
    instance: wgpu::Instance,
    adapter: Option<wgpu::Adapter>,
    device: Option<wgpu::Device>,
    queue: Option<wgpu::Queue>,
    res: Option<Resources>,
    scene_entry: &'static str,
    pub scale: u32,
}

struct Resources {
    format: wgpu::TextureFormat,
    uniforms: wgpu::Buffer,
    scene_pipeline: wgpu::RenderPipeline,
    scene_bind: wgpu::BindGroup,
    blit_pipeline: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

/// 출력(모니터) 하나의 화면
pub struct Target {
    surface: wgpu::Surface<'static>,
    config: Option<wgpu::SurfaceConfiguration>,
    low: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl Gpu {
    pub fn new(scene: &str, scale: u32) -> Self {
        let instance =
            wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..Default::default() });
        // Scenes with fine detail (fish, leaves) cap the render divisor so they stay sharp
        let (scene_entry, max_scale) = match scene {
            "aurora" => ("fs_aurora", 8),
            "aquarium" => ("fs_aquarium", 2),
            "valley" | "stream" => ("fs_valley", 2),
            _ => ("fs_fire", 8),
        };
        let scale = scale.clamp(1, max_scale);
        Gpu { instance, adapter: None, device: None, queue: None, res: None, scene_entry, scale }
    }

    /// Wayland 표면으로 그릴 대상을 만든다.
    ///
    /// # Safety
    /// `display` 와 `surface` 는 이 Target 보다 오래 살아 있는 Wayland 객체여야 한다.
    pub unsafe fn target(&mut self, display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Option<Target> {
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
        let rd = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(NonNull::new(display)?));
        let rw = RawWindowHandle::Wayland(WaylandWindowHandle::new(NonNull::new(surface)?));
        let surface = unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: rd,
                    raw_window_handle: rw,
                })
                .ok()?
        };
        if self.adapter.is_none() {
            // 화면을 그리는 GPU(노트북이면 내장 그래픽)를 고른다
            let adapter = pollster::block_on(self.instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            }))?;
            let (device, queue) = pollster::block_on(adapter.request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("omaafk"),
                    required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                    ..Default::default()
                },
                None,
            ))
            .ok()?;
            self.adapter = Some(adapter);
            self.device = Some(device);
            self.queue = Some(queue);
        }
        Some(Target { surface, config: None, low: None })
    }

    pub fn adapter_name(&self) -> String {
        self.adapter.as_ref().map(|a| a.get_info().name).unwrap_or_default()
    }

    fn resources(&mut self, format: wgpu::TextureFormat) -> &Resources {
        if self.res.as_ref().is_some_and(|r| r.format == format) {
            return self.res.as_ref().unwrap();
        }
        let device = self.device.as_ref().unwrap();
        let scene_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let blit_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit"),
            source: wgpu::ShaderSource::Wgsl(include_str!("blit.wgsl").into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let scene_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline =
            |module: &wgpu::ShaderModule, entry: &str, layout: &wgpu::BindGroupLayout, fmt: wgpu::TextureFormat| {
                let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: &[layout],
                    push_constant_ranges: &[],
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pl),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some(entry),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: fmt,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
            };
        let scene_pipeline = pipeline(&scene_mod, self.scene_entry, &scene_layout, format);
        let blit_pipeline = pipeline(&blit_mod, "fs_blit", &blit_layout, format);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        self.res =
            Some(Resources { format, uniforms, scene_pipeline, scene_bind, blit_pipeline, blit_layout, sampler });
        self.res.as_ref().unwrap()
    }

    /// 표면 크기가 정해지거나 바뀌었을 때 (물리 픽셀)
    pub fn configure(&mut self, t: &mut Target, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        let adapter = self.adapter.as_ref().unwrap();
        let caps = t.surface.get_capabilities(adapter);
        // 셰이더가 감마를 직접 다루므로 sRGB 가 아닌 형식을 고른다
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        t.surface.configure(self.device.as_ref().unwrap(), &config);
        t.config = Some(config);
        let scale = self.scale;
        self.resources(format);
        let res = self.res.as_ref().unwrap();
        let (lw, lh) = ((w / scale).max(1), (h / scale).max(1));
        let device = self.device.as_ref().unwrap();
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("low-res scene"),
            size: wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &res.blit_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&res.sampler) },
            ],
        });
        t.low = Some((view, bind));
    }

    pub fn render(&mut self, t: &mut Target, u: Uniforms) {
        let (Some(config), Some((low_view, blit_bind)), Some(res), Some(device), Some(queue)) =
            (&t.config, &t.low, &self.res, &self.device, &self.queue)
        else {
            return;
        };
        queue.write_buffer(&res.uniforms, 0, bytemuck::bytes_of(&u));
        let frame = match t.surface.get_current_texture() {
            Ok(f) => f,
            Err(_) => {
                t.surface.configure(device, config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = device.create_command_encoder(&Default::default());
        for (target, pipeline, bind) in
            [(low_view, &res.scene_pipeline, &res.scene_bind), (&view, &res.blit_pipeline, blit_bind)]
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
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
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([enc.finish()]);
        frame.present();
    }
}
