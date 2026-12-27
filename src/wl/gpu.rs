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
    /// Outside the aquarium's window: 0 winter .. 3 autumn
    pub season: f32,
    pub _pad: f32,
    /// Per-agent state: 1 idle, 2 working, 3 done, 4 blocked (up to 16)
    pub agents: [f32; 16],
    /// The aquarium's betta this frame, from betta::Betta::params
    pub betta: [[f32; 4]; 2],
}

pub struct Gpu {
    instance: wgpu::Instance,
    adapter: Option<wgpu::Adapter>,
    device: Option<wgpu::Device>,
    queue: Option<wgpu::Queue>,
    /// One for each scene shown: monitors with the same scene share it
    res: Vec<Resources>,
    scale: u32,
    season: usize,
}

struct Resources {
    /// The scene's fragment shader
    scene: &'static str,
    format: wgpu::TextureFormat,
    uniforms: wgpu::Buffer,
    scene_pipeline: wgpu::RenderPipeline,
    scene_bind: wgpu::BindGroup,
    blit_pipeline: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Whether the blit pipeline is the scene's own second pass: it takes the scene's bind group
    /// too (group 0), and the low texture and the betta's picture, if any, as group 1
    finishes: bool,
    /// The aquarium's betta
    fish: Option<FishRes>,
    /// What draws the things in the tank, and where they are this frame
    things: Option<(wgpu::RenderPipeline, wgpu::Buffer)>,
}

/// A WebP image as RGBA8, premultiplied when it has alpha
fn webp(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    decode(bytes, true)
}

fn decode(bytes: &[u8], premultiply: bool) -> Option<(u32, u32, Vec<u8>)> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = d.dimensions();
    let mut buf = vec![0u8; d.output_buffer_size()?];
    d.read_image(&mut buf).ok()?;
    let rgba = if d.has_alpha() && !premultiply {
        buf
    } else if d.has_alpha() {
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

/// A texture's view as an array, or as its one layer
fn view(t: wgpu::Texture, array: bool) -> wgpu::TextureView {
    let dimension = if array { wgpu::TextureViewDimension::D2Array } else { wgpu::TextureViewDimension::D2 };
    t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
}

fn blank() -> (u32, u32, Vec<u8>) {
    (1, 1, vec![0u8; 4])
}

/// The aquarium's pictures (scenes/blender/, aquarium/CREDITS.md): the room with the empty tank,
/// this season (its alpha marks the window panes and the sand), and all that stands in it on one
/// sheet. Other scenes get one clear texel for each.
/// What scene.wgsl has at bindings 3 and 4: the room and the things in the tank, the land under
/// the aurora, or nothing
fn pictures(device: &wgpu::Device, queue: &wgpu::Queue, scene: &str, season: usize) -> [wgpu::TextureView; 2] {
    if scene == "fs_aurora" {
        let land = decode(include_bytes!("aurora/land.webp"), false).unwrap_or_else(blank);
        let none = blank();
        return [
            view(texture(device, queue, "land", land.0, land.1, &[land.2]), true),
            view(texture(device, queue, "things", none.0, none.1, &[none.2]), false),
        ];
    }
    let season = (scene == "fs_aquarium").then_some(season);
    let rooms: [&[u8]; 4] = [
        include_bytes!("aquarium/winter.webp"),
        include_bytes!("aquarium/spring.webp"),
        include_bytes!("aquarium/summer.webp"),
        include_bytes!("aquarium/autumn.webp"),
    ];
    // decoding takes a while: a thread each
    let (room, things) = std::thread::scope(|s| {
        let room = s.spawn(|| season.and_then(|n| decode(rooms[n % 4], false)).unwrap_or_else(blank));
        let things = season.and_then(|_| webp(include_bytes!("aquarium/things.webp"))).unwrap_or_else(blank);
        (room.join().unwrap(), things)
    });
    [
        view(texture(device, queue, "room", room.0, room.1, &[room.2]), true),
        view(texture(device, queue, "things", things.0, things.1, &[things.2]), false),
    ]
}

const FISH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const FISH_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
const FISH_SAMPLES: u32 = 4;

/// What draws the betta (fish.rs, fish.wgsl) into its own picture
struct FishRes {
    solid: wgpu::RenderPipeline,
    clear: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    pose: wgpu::Buffer,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: [std::ops::Range<u32>; 4],
}

/// The betta's picture for one screen, and what it is drawn with
struct FishTarget {
    samples: wgpu::TextureView,
    depth: wgpu::TextureView,
    picture: wgpu::TextureView,
}

impl Target {
    pub fn is_aquarium(&self) -> bool {
        self.scene == "fs_aquarium"
    }
}

impl FishRes {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let (w, h, skin) = webp(include_bytes!("aquarium/betta.webp")).unwrap_or_else(blank);
        let mesh = super::fish::mesh(|u, v| {
            let x = ((u * w as f32) as i32).clamp(0, w as i32 - 1) as usize;
            let y = ((v * h as f32) as i32).clamp(0, h as i32 - 1) as usize;
            skin[(y * w as usize + x) * 4 + 3] as f32 / 255.0
        });
        let skin = view(texture(device, queue, "betta", w, h, &[skin]), false);
        let (w, h, fin) = webp(include_bytes!("aquarium/fin.webp")).unwrap_or_else(blank);
        let fin = view(texture(device, queue, "breast fin", w, h, &[fin]), false);
        let buffer = |label, data: &[u8], usage| {
            let b = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: data.len() as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&b, 0, data);
            b
        };
        let vertices = buffer("betta", bytemuck::cast_slice(&mesh.vertices), wgpu::BufferUsages::VERTEX);
        let indices = buffer("betta", bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX);
        let pose = buffer("pose", &[0; std::mem::size_of::<super::betta::Pose>()], wgpu::BufferUsages::UNIFORM);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fish"),
            source: wgpu::ShaderSource::Wgsl(include_str!("fish.wgsl").into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let frag = wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fish"),
            entries: &[
                entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, uniform),
                entry(1, frag, picture),
                entry(2, frag, picture),
                entry(3, frag, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fish"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: pose.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&skin) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&fin) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry: &str, solid: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<super::fish::Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x2, 3 => Float32x2],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FISH_FORMAT,
                        blend: (!solid).then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: FISH_DEPTH,
                    depth_write_enabled: solid,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: FISH_SAMPLES, ..Default::default() },
                multiview: None,
                cache: None,
            })
        };
        FishRes {
            solid: pipeline("fs_solid", true),
            clear: pipeline("fs_clear", false),
            bind,
            pose,
            vertices,
            indices,
            parts: mesh.parts,
        }
    }

    /// A picture as sharp as the betta gets on a screen this many pixels high
    fn target(device: &wgpu::Device, screen: u32) -> FishTarget {
        let w = (screen as f32 * 0.54).clamp(300.0, 1344.0) as u32;
        let make = |format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("betta's picture"),
                    size: wgpu::Extent3d { width: w, height: w * 8 / 10, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        FishTarget {
            samples: make(FISH_FORMAT, FISH_SAMPLES, wgpu::TextureUsages::empty()),
            depth: make(FISH_DEPTH, FISH_SAMPLES, wgpu::TextureUsages::empty()),
            picture: make(FISH_FORMAT, 1, wgpu::TextureUsages::TEXTURE_BINDING),
        }
    }

    fn draw(&self, enc: &mut wgpu::CommandEncoder, t: &FishTarget, right: bool) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("betta"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &t.samples,
                resolve_target: Some(&t.picture),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        // the far breast fin first, the near one last: which is which depends on where it heads
        let order = if right { [3, 1, 0, 2] } else { [2, 0, 1, 3] };
        for pipeline in [&self.solid, &self.clear] {
            pass.set_pipeline(pipeline);
            for i in order {
                pass.draw_indexed(self.parts[i].clone(), 0, 0..1);
            }
        }
    }
}

/// 출력(모니터) 하나의 화면. 장면은 모니터마다 다를 수 있다.
pub struct Target {
    scene: &'static str,
    /// The scene is worked out at 1/scale of the resolution
    pub scale: u32,
    /// Which of Gpu.res draws it, known once it has a size
    res: usize,
    surface: wgpu::Surface<'static>,
    config: Option<wgpu::SurfaceConfiguration>,
    low: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    fish: Option<FishTarget>,
    /// frames drawn since it got its size
    frame: u32,
}

impl Gpu {
    pub fn new(scale: u32, season: usize) -> Self {
        let instance =
            wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..Default::default() });
        Gpu { instance, adapter: None, device: None, queue: None, res: Vec::new(), scale, season }
    }

    /// Wayland 표면으로 그릴 대상을 만든다.
    ///
    /// # Safety
    /// `display` 와 `surface` 는 이 Target 보다 오래 살아 있는 Wayland 객체여야 한다.
    pub unsafe fn target(
        &mut self,
        scene: &str,
        display: *mut std::ffi::c_void,
        surface: *mut std::ffi::c_void,
    ) -> Option<Target> {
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
        // Scenes with fine detail (leaves, the aquarium's caustics) cap the render divisor so they stay sharp
        let (scene, max_scale) = match scene {
            "aurora" => ("fs_aurora", 8),
            "aquarium" => ("fs_aquarium", 2),
            "valley" | "stream" => ("fs_valley", 2),
            _ => ("fs_fire", 8),
        };
        let scale = self.scale.clamp(1, max_scale);
        Some(Target { scene, scale, res: 0, surface, config: None, low: None, frame: 0, fish: None })
    }

    pub fn season(&self) -> usize {
        self.season
    }

    pub fn adapter_name(&self) -> String {
        self.adapter.as_ref().map(|a| a.get_info().name).unwrap_or_default()
    }

    /// What draws this scene, as an index into `res`
    fn resources(&mut self, scene: &'static str, format: wgpu::TextureFormat) -> usize {
        if let Some(i) = self.res.iter().position(|r| (r.scene, r.format) == (scene, format)) {
            return i;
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
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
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
        let aquarium = scene == "fs_aquarium";
        let [room_view, things_view] = pictures(device, self.queue.as_ref().unwrap(), scene, self.season);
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
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sprite_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&room_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&things_view) },
            ],
        });
        let mut blit_entries = vec![
            tex_entry(0, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ];
        if aquarium {
            blit_entries.push(tex_entry(2, wgpu::TextureViewDimension::D2));
        }
        let blit_layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("blit"), entries: &blit_entries });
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
        let scene_pipeline = pipeline(&scene_mod, scene, &[&scene_layout], format);
        // the aquarium's blit draws the room and the tank at full resolution
        // over the light (caustics, shafts) worked out at low resolution
        let fish = aquarium.then(|| FishRes::new(device, self.queue.as_ref().unwrap()));
        let (blit_pipeline, finishes) = match scene {
            "fs_aquarium" => (pipeline(&scene_mod, "fs_aquarium_comp", &[&scene_layout, &blit_layout], format), true),
            "fs_aurora" => (pipeline(&scene_mod, "fs_aurora_comp", &[&scene_layout, &blit_layout], format), true),
            _ => (pipeline(&blit_mod, "fs_blit", &[&blit_layout], format), false),
        };
        let things = aquarium.then(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&scene_layout, &blit_layout],
                push_constant_ranges: &[],
            });
            let size = std::mem::size_of::<super::tank::Quad>() as u64;
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("things"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &scene_mod,
                    entry_point: Some("vs_piece"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: size,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &scene_mod,
                    entry_point: Some("fs_piece"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            });
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("things"),
                size: size * super::tank::MAX_QUADS as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            (pipeline, buffer)
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        self.res.push(Resources {
            scene,
            format,
            uniforms,
            scene_pipeline,
            scene_bind,
            blit_pipeline,
            blit_layout,
            sampler,
            finishes,
            fish,
            things,
        });
        self.res.len() - 1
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
        t.res = self.resources(t.scene, format);
        let res = &self.res[t.res];
        let (lw, lh) = ((w / t.scale).max(1), (h / t.scale).max(1));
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
        let fish = res.fish.is_some().then(|| FishRes::target(device, h));
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&res.sampler) },
        ];
        if let Some(f) = &fish {
            entries.push(wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&f.picture) });
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit"),
            layout: &res.blit_layout,
            entries: &entries,
        });
        t.fish = fish;
        t.low = Some((view, bind));
        t.frame = 0;
    }

    pub fn render(&mut self, t: &mut Target, u: Uniforms, betta: Option<&super::betta::Betta>) {
        let (Some(config), Some((low_view, blit_bind)), Some(res), Some(device), Some(queue)) =
            (&t.config, &t.low, self.res.get(t.res), &self.device, &self.queue)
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
        let mut count = 0;
        if let (Some((_, buffer)), Some(betta)) = (&res.things, betta) {
            let quads = super::tank::quads(betta);
            count = quads.len() as u32;
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&quads));
        }
        if let (Some(fish), Some(target), Some(pose)) = (&res.fish, &t.fish, betta.map(|b| b.pose())) {
            queue.write_buffer(&fish.pose, 0, bytemuck::bytes_of(&pose));
            fish.draw(&mut enc, target, pose.spine[8][2] > 0.0);
        }
        for (pass_i, (target, pipeline, bind)) in
            [(low_view, &res.scene_pipeline, &res.scene_bind), (&view, &res.blit_pipeline, blit_bind)]
                .into_iter()
                .enumerate()
        {
            // the aurora is slow and soft: its light is worked out every other frame, while stars
            // and water are drawn in each
            if pass_i == 0 && t.scene == "fs_aurora" && t.frame % 2 == 1 {
                continue;
            }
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
            if pass_i == 1 && res.finishes {
                pass.set_bind_group(0, &res.scene_bind, &[]);
                pass.set_bind_group(1, bind, &[]);
            } else {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
            if let (1, Some((pipeline, buffer))) = (pass_i, &res.things) {
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..72, 0..count);
            }
        }
        queue.submit([enc.finish()]);
        frame.present();
        t.frame = t.frame.wrapping_add(1);
    }
}
