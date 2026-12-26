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
    /// The aquarium's betta this frame, from betta::Betta::params
    pub betta: [[f32; 4]; 4],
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
    /// The blit pipeline takes the scene's bind group too (group 0) and the low texture as group 1 (aquarium)
    fish_pass: bool,
}

/// A WebP image as RGBA8, premultiplied when it has alpha
fn webp(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = d.dimensions();
    let mut buf = vec![0u8; d.output_buffer_size()?];
    d.read_image(&mut buf).ok()?;
    let rgba = if d.has_alpha() {
        for px in buf.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            for c in &mut px[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
        buf
    } else {
        buf.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect()
    };
    Some((w, h, rgba))
}

/// A 2D texture (array) with a box-filtered mip chain; `layers` holds each layer's RGBA8.
/// Rgba8Unorm, not sRGB: the scene shaders blend in display space.
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    w: u32,
    h: u32,
    layers: &[Vec<u8>],
) -> wgpu::Texture {
    let levels = if w * h > 1 { (w.min(h) as f32).log2() as u32 - 3 } else { 1 }.max(1);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers.len() as u32 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, data) in layers.iter().enumerate() {
        let mut data = data.clone();
        let (mut lw, mut lh) = (w, h);
        for level in 0..levels {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
                wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
            );
            if level + 1 < levels {
                let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
                let mut next = vec![0u8; (nw * nh * 4) as usize];
                for y in 0..nh {
                    for x in 0..nw {
                        for c in 0..4 {
                            let at = |xx: u32, yy: u32| {
                                data[((yy.min(lh - 1) * lw + xx.min(lw - 1)) * 4 + c) as usize] as u32
                            };
                            let s = at(2 * x, 2 * y)
                                + at(2 * x + 1, 2 * y)
                                + at(2 * x, 2 * y + 1)
                                + at(2 * x + 1, 2 * y + 1);
                            next[((y * nw + x) * 4 + c) as usize] = ((s + 2) / 4) as u8;
                        }
                    }
                }
                data = next;
                (lw, lh) = (nw, nh);
            }
        }
    }
    tex
}

/// The aquarium's pictures (scenes/blender/, aquarium/CREDITS.md): the betta's clips as layers
/// of one array, the tank's plants as another, a layer a depth and the empty tank last, and
/// the shader's masks.
/// Other scenes get one clear texel for each.
fn aquarium_textures(device: &wgpu::Device, queue: &wgpu::Queue, on: bool) -> [wgpu::TextureView; 3] {
    let blank = || (1, 1, vec![0u8; 4]);
    let load = |b: &[u8]| if on { webp(b).unwrap_or_else(blank) } else { blank() };
    let (bw, bh, atlas) = load(include_bytes!("aquarium/betta.webp"));
    // 8 frames a row
    let (fw, fh) = if on { (bw / 8, bw / 8 * 3 / 4) } else { (1, 1) };
    let n = if on { 8 * (bh / fh) } else { 1 };
    let frames: Vec<Vec<u8>> = (0..n)
        .map(|i| {
            let (cx, cy) = ((i % 8) * fw, (i / 8) * fh);
            let mut f = Vec::with_capacity((fw * fh * 4) as usize);
            for y in 0..fh {
                let at = (((cy + y) * bw + cx) * 4) as usize;
                f.extend_from_slice(&atlas[at..at + (fw * 4) as usize]);
            }
            f
        })
        .collect();
    let betta = texture(device, queue, "betta", fw, fh, &frames);
    let array = |t: wgpu::Texture| {
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    };
    let layers: [&[u8]; 9] = [
        include_bytes!("aquarium/layer_0.webp"),
        include_bytes!("aquarium/layer_1.webp"),
        include_bytes!("aquarium/layer_2.webp"),
        include_bytes!("aquarium/layer_3.webp"),
        include_bytes!("aquarium/layer_4.webp"),
        include_bytes!("aquarium/layer_5.webp"),
        include_bytes!("aquarium/layer_6.webp"),
        include_bytes!("aquarium/layer_7.webp"),
        include_bytes!("aquarium/water.webp"),
    ];
    // decoding takes a while: a thread each
    let layers: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = layers.iter().map(|b| s.spawn(|| load(b))).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let (pw, ph) = (layers[0].0, layers[0].1);
    let layers: Vec<Vec<u8>> = layers.into_iter().map(|l| l.2).collect();
    let plants = texture(device, queue, "plants", pw, ph, &layers);
    let flat = |label: &str, b: &[u8]| {
        let (w, h, d) = load(b);
        texture(device, queue, label, w, h, &[d]).create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            ..Default::default()
        })
    };
    [array(betta), array(plants), flat("masks", include_bytes!("aquarium/aux.webp"))]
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
        // Scenes with fine detail (leaves, the aquarium's caustics) cap the render divisor so they stay sharp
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

    pub fn is_aquarium(&self) -> bool {
        self.scene_entry == "fs_aquarium"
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
        let tex_entry = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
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
                tex_entry(1, wgpu::TextureViewDimension::D2Array),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(3, wgpu::TextureViewDimension::D2Array),
                tex_entry(4, wgpu::TextureViewDimension::D2),
            ],
        });
        let aquarium = self.scene_entry == "fs_aquarium";
        let [betta_view, plants_view, masks_view] = aquarium_textures(device, self.queue.as_ref().unwrap(), aquarium);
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
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&betta_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sprite_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&plants_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&masks_view) },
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
        // the aquarium's blit draws the tank, the betta and the front plants at full resolution
        // over the light (caustics, shafts) worked out at low resolution
        let fish_pass = aquarium;
        let blit_pipeline = if fish_pass {
            pipeline(&scene_mod, "fs_aquarium_comp", &[&scene_layout, &blit_layout], format)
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
