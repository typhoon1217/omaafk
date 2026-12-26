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
    /// The aquarium's fish this frame, from fish_params: [x, y, length, heading], [swim phase, state, depth, kind]
    pub fish: [[f32; 8]; 16],
}

/// scene.wgsl's hash_i: an integer lattice hash, the same bits on every GPU and here
fn hash_i(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(1597334673) ^ (y as u32).wrapping_mul(3812015801);
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(3266489917);
    h ^= h >> 16;
    (h >> 8) as f32 * (1.0 / 16777216.0)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the aquarium's fish are at time t, worked out once a frame instead of once a pixel:
/// one fish per agent (its state picks the species and how it swims), at least five.
pub fn fish_params(t: f32, aspect: f32, n: f32, agents: &[f32; 16]) -> [[f32; 8]; 16] {
    let k = (1.0f32 / aspect.max(0.01)).max(1.0);
    let (w, h) = (aspect * k, k);
    let total = n.max(5.0).clamp(0.0, 16.0);
    let mut out = [[0.0; 8]; 16];
    for (i, slot) in out.iter_mut().enumerate().take(total as usize) {
        let ii = i as i32;
        let h1 = |salt: i32| hash_i(ii, salt);
        let fi = i as f32;
        let st = if fi < n { agents[i] } else { 0.0 };
        let mut z = 1.0 - (fi + 0.5) / total;
        if st > 3.5 {
            z = z.min(0.25);
        }
        // 0 goldfish (working), 1 gourami (idle), 2 tetra (done), 3 betta (blocked); ambient fish any
        let kind = if st > 3.5 {
            3
        } else if st > 2.5 {
            2
        } else if st > 1.5 {
            0
        } else if st > 0.5 {
            1
        } else {
            (h1(37) * 4.0) as i32 % 4
        };
        let mut s = (0.13 + 0.06 * h1(11)) * h * (1.0 + (0.5 - 1.0) * z);
        if kind == 2 {
            s *= 0.65;
        }
        let mut speed = 0.06;
        let mut yb = 0.32 + 0.5 * h1(13);
        if st > 3.5 {
            speed = 0.0;
            yb = 0.80 + 0.06 * h1(13);
        } else if st > 2.5 {
            speed = 0.08;
        } else if st > 1.5 {
            speed = 0.17 * (0.8 + 0.4 * h1(17));
        } else if st > 0.5 {
            speed = 0.03;
            yb = 0.24 + 0.1 * h1(13);
        }
        speed *= 1.0 + (0.6 - 1.0) * z;
        let span = (w - 2.0 * s).max(0.1);
        let f = (t * speed / span * 0.5 + h1(19)).rem_euclid(1.0);
        let tri = (f * 2.0 - 1.0).abs();
        let mut x = s + tri * span;
        let turn = smoothstep(0.0, 0.03, f.min((f - 0.5).abs()).min(1.0 - f));
        let mut dir = if f > 0.5 { 1.0 } else { -1.0 } * turn.max(0.12);
        if st > 3.5 {
            x = w * (0.2 + 0.6 * h1(21)) + (t * 0.4 + fi).sin() * 0.02 * h;
            dir = if h1(23) > 0.5 { 1.0 } else { -1.0 };
        }
        let y = (yb + (t * (0.3 + speed * 3.0) + h1(29) * std::f32::consts::TAU).sin() * 0.025) * h;
        let wig = t * (3.0 + speed * 40.0 + if st > 3.5 { 6.0 } else { 0.0 }) + h1(31) * std::f32::consts::TAU;
        *slot = [x, y, s, dir, wig % (std::f32::consts::TAU * 1000.0), st, z, kind as f32];
    }
    out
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
    /// The blit pipeline takes the scene's bind group too (group 0) and the low texture as group 1
    fish_pass: bool,
}

/// The fish atlas (premultiplied RGBA, sRGB) with its mip chain, or one clear texel
fn sprite_texture(device: &wgpu::Device, queue: &wgpu::Queue, fish: bool) -> wgpu::Texture {
    let pm = fish.then(|| tiny_skia::Pixmap::decode_png(include_bytes!("fish.png")).ok()).flatten();
    let (w, h, mut data) = match &pm {
        Some(p) => (p.width(), p.height(), p.data().to_vec()),
        None => (1, 1, vec![0u8; 4]),
    };
    let levels = if pm.is_some() { 6 } else { 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprites"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let (mut lw, mut lh) = (w, h);
    for level in 0..levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
            wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
        );
        if level + 1 < levels {
            // a 2x2 box filter for the next level
            let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
            let mut next = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let at =
                            |xx: u32, yy: u32| data[((yy.min(lh - 1) * lw + xx.min(lw - 1)) * 4 + c) as usize] as u32;
                        let s =
                            at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                        next[((y * nw + x) * 4 + c) as usize] = ((s + 2) / 4) as u8;
                    }
                }
            }
            data = next;
            (lw, lh) = (nw, nh);
        }
    }
    tex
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // the aquarium's fish, rendered in Blender (scenes/blender/fish.py); other scenes get a blank texel
        let sprites = sprite_texture(device, self.queue.as_ref().unwrap(), self.scene_entry == "fs_aquarium");
        let sprite_view = sprites.create_view(&Default::default());
        let sprite_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let scene_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sprite_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sprite_sampler) },
            ],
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
            |module: &wgpu::ShaderModule, entry: &str, layouts: &[&wgpu::BindGroupLayout], fmt: wgpu::TextureFormat| {
                let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: None,
                    bind_group_layouts: layouts,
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
        let scene_pipeline = pipeline(&scene_mod, self.scene_entry, &[&scene_layout], format);
        // the aquarium's blit also draws its fish, at full resolution
        let fish_pass = self.scene_entry == "fs_aquarium";
        let blit_pipeline = if fish_pass {
            pipeline(&scene_mod, "fs_aquarium_fish", &[&scene_layout, &blit_layout], format)
        } else {
            pipeline(&blit_mod, "fs_blit", &[&blit_layout], format)
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        self.res = Some(Resources {
            format,
            uniforms,
            scene_pipeline,
            scene_bind,
            blit_pipeline,
            blit_layout,
            sampler,
            fish_pass,
        });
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
        for (pass_i, (target, pipeline, bind)) in
            [(low_view, &res.scene_pipeline, &res.scene_bind), (&view, &res.blit_pipeline, blit_bind)]
                .into_iter()
                .enumerate()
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
            if pass_i == 1 && res.fish_pass {
                pass.set_bind_group(0, &res.scene_bind, &[]);
                pass.set_bind_group(1, bind, &[]);
            } else {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        queue.submit([enc.finish()]);
        frame.present();
    }
}
