//! Drawing with wgpu into textures (one per view), shown by egui or saved to a file.
use kernel::{Mesh, sculpt::Sculpt, volume::Volume};
use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::wgpu::{self, util::DeviceExt};
use kernel::glam::{Affine3A, Mat4, Vec3, Vec4};

pub const NO_CLIP: [Vec4; 2] = [Vec4::new(0.0, 0.0, 0.0, 1.0); 2];

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex { pos: Vec3, normal: [i8; 4] }

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Line { pub a: Vec3, pub b: Vec3, pub color: [u8; 4] }

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals { view_proj: Mat4, vox: [[f32; 4]; 4], right: [f32; 4], up: [f32; 4], back: [f32; 4], size: [f32; 4], window: [f32; 4], clip: [[f32; 4]; 2] }

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ObjectUniform { model: Mat4, color: [f32; 4], look: Look, pad: [[f32; 4]; 7] }
const STRIDE: u64 = size_of::<ObjectUniform>() as u64; // 256, what every card accepts as an offset

/// How the brush region and the wireframe appear on an object.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Look {
    /// Centre (object coordinates) and radius of the ball.
    pub ball: [f32; 4],
    pub tint: [f32; 4], // colour, strength
    /// Region (0 none, 1 ball, 2 walked on the surface), hardness, wireframe, flat colour.
    pub mode: [f32; 4],
    /// Colour of a painted zone; alpha 0: the darkness of a protected one.
    pub paint: [f32; 4],
}

pub struct GpuMesh { vertices: wgpu::Buffer, zone: Option<wgpu::Buffer>, indices: wgpu::Buffer, count: u32 }

#[derive(Clone, Copy)]
pub struct Draw<'a> { pub mesh: &'a GpuMesh, pub pose: Affine3A, pub color: [f32; 4], pub look: Look }

pub struct Target {
    pub size: [u32; 2],
    pub color: wgpu::Texture,
    pub view: wgpu::TextureView,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    globals: wgpu::Buffer,
    objects: wgpu::Buffer,
    quads: wgpu::Buffer,
    lines: wgpu::Buffer,
}

/// What a view draws. `quads`: slices, four corners each (a, b, c, d around the rectangle).
pub struct Frame<'a> {
    pub view_proj: Mat4,
    pub axes: [Vec3; 3], // right, up, back
    /// Opaque ones, then transparent ones: small before large, so that what is inside shows.
    pub meshes: &'a [Draw<'a>],
    pub quads: &'a [[Vec3; 4]],
    /// Hidden by what is in front of them.
    pub deep_lines: &'a [Line],
    /// Always visible.
    pub lines: &'a [Line],
    /// Section planes: nothing beyond is drawn.
    pub clip: [Vec4; 2],
    pub line_width: f32,
    pub window: (f32, f32),
    pub background: [f64; 3],
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    global_layout: wgpu::BindGroupLayout,
    object_layout: wgpu::BindGroupLayout,
    mesh: [wgpu::RenderPipeline; 3], // opaque, depth alone, blended
    zone: [wgpu::RenderPipeline; 3],
    /// Wireframe without the card's help: its layout, its pipelines, and one empty zone.
    pulled: Option<(wgpu::BindGroupLayout, [wgpu::RenderPipeline; 3], wgpu::Buffer)>,
    deep: wgpu::RenderPipeline,
    slice: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    volume: wgpu::TextureView,
    vox: [[f32; 4]; 4],
}

impl Gpu {
    /// `storage`: the card lets a vertex read a buffer freely.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, storage: bool) -> Self {
        let helped = device.features().contains(FEATURES);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(shader(helped, storage).into()) });
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let uniform = |binding, moving| wgpu::BindGroupLayoutEntry {
            binding, visibility: both, count: None,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: moving, min_binding_size: None },
        };
        let texture = wgpu::BindGroupLayoutEntry {
            binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, count: None,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Sint, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false },
        };
        let global_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[uniform(0, false), texture] });
        let object_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[uniform(0, true)] });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&global_layout), Some(&object_layout)], immediate_size: 0 });
        let read = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX, count: None,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None } };
        let by_hand = (!helped && storage).then(|| {
            let own = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[read(0), read(1), read(2)] });
            let all = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&global_layout), Some(&object_layout), Some(&own)], immediate_size: 0 });
            (own, all)
        });
        let flat = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&global_layout)], immediate_size: 0 });
        let blended = [Some(wgpu::ColorTargetState { format: FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })];
        let no_color = [Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })];
        let pipeline = |vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], topology, depth_write, compare, blend: bool| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(vs), layout: Some(if vs == "pulled_vs" { &by_hand.as_ref().unwrap().1 } else if fs == "mesh_fs" || fs == "depth_fs" { &layout } else { &flat }),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
            primitive: wgpu::PrimitiveState { topology, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(depth_write), depth_compare: Some(compare), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets: if fs == "depth_fs" { &no_color } else if blend { &blended } else { &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })] } }),
            multiview_mask: None, cache: None,
        });
        use wgpu::{CompareFunction::*, PrimitiveTopology::*, VertexStepMode};
        let vertex = wgpu::VertexBufferLayout { array_stride: 16, step_mode: VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4] };
        let distance = wgpu::VertexBufferLayout { array_stride: 4, step_mode: VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![2 => Float32] };
        let three = |vs, buffers: &[Option<wgpu::VertexBufferLayout>]| [pipeline(vs, "mesh_fs", buffers, TriangleList, true, Less, false), pipeline(vs, "depth_fs", buffers, TriangleList, true, Less, false), pipeline(vs, "mesh_fs", buffers, TriangleList, false, LessEqual, true)];
        let mesh = three("mesh_vs", &[Some(vertex.clone())]);
        let zone = three("zone_vs", &[Some(vertex), Some(distance)]);
        let pulled_three = by_hand.is_some().then(|| three("pulled_vs", &[]));
        let slice = pipeline("slice_vs", "slice_fs", &[Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] })], TriangleList, true, LessEqual, false);
        let segments = [Some(wgpu::VertexBufferLayout { array_stride: 28, step_mode: VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4] })];
        let line = pipeline("line_vs", "line_fs", &segments, TriangleStrip, false, Always, true);
        let deep = pipeline("deep_vs", "line_fs", &segments, TriangleStrip, false, LessEqual, true);
        let volume = Self::volume_texture(&device, [1; 3]).create_view(&Default::default());
        let pulled = by_hand.zip(pulled_three).map(|((own, _), p)| {
            (own, p, device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 4, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }))
        });
        Self { device, queue, global_layout, object_layout, mesh, zone, pulled, deep, slice, line, volume, vox: [[-10.0; 4]; 4] }
    }

    pub fn can_wire(&self) -> bool { self.device.features().contains(FEATURES) || self.pulled.is_some() }

    /// What the vertices of a mesh may be used for.
    fn uses(&self, u: wgpu::BufferUsages) -> wgpu::BufferUsages { if self.pulled.is_some() { u | wgpu::BufferUsages::STORAGE } else { u } }

    /// Without a window: tests, images, measurements. `helped`: with all that the card offers.
    pub fn headless(helped: bool) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY, flags: Default::default(), memory_budget_thresholds: Default::default(), backend_options: Default::default(), display: None,
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("carte graphique");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: if helped { features(&adapter) } else { wgpu::Features::empty() }, required_limits: limits(), ..Default::default() })).expect("carte graphique");
        Self::new(device, queue, storage(&adapter))
    }

    fn volume_texture(device: &wgpu::Device, s: [usize; 3]) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cbct"), size: wgpu::Extent3d { width: s[0] as u32, height: s[1] as u32, depth_or_array_layers: s[2] as u32 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D3, format: wgpu::TextureFormat::R16Sint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
        })
    }

    pub fn set_volume(&mut self, v: &Volume) {
        let texture = Self::volume_texture(&self.device, v.size);
        let [w, h, d] = v.size;
        for k in 0..d {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: k as u32 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&v.data[k * w * h..(k + 1) * w * h]),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * w as u32), rows_per_image: Some(h as u32) },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
            if k % 64 == 63 { self.queue.submit([]); } // hand the staging memory over in parts
        }
        self.volume = texture.create_view(&Default::default());
        let o = v.inv * -v.origin;
        self.vox = [v.inv.x_axis, v.inv.y_axis, v.inv.z_axis, o].map(|c| c.extend(0.0).into());
    }

    pub fn upload(&self, m: &Mesh, zones: Option<&[f32]>) -> GpuMesh { self.upload_parts(&m.verts, m.normals(), zones, &m.tris) }

    /// A made part: its cut edges stay sharp.
    pub fn upload_crisp(&self, m: &Mesh, zones: Option<&[f32]>) -> GpuMesh {
        let (from, normals, tris) = kernel::topology::crisp(m, 30.0);
        let pos: Vec<Vec3> = from.iter().map(|i| m.verts[*i as usize]).collect();
        let zones: Option<Vec<f32>> = zones.map(|z| from.iter().map(|i| z[*i as usize]).collect());
        self.upload_parts(&pos, &normals, zones.as_deref(), &tris)
    }

    pub fn upload_sculpt(&self, s: &Sculpt) -> GpuMesh {
        let mut g = self.upload_parts(&s.pos, &s.normals, Some(&s.mask), &s.tris);
        g.zone = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&s.zone), usage: self.uses(wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST) }));
        g
    }

    pub fn update_zone(&self, g: &GpuMesh, s: &Sculpt, runs: &[std::ops::Range<u32>]) {
        for r in runs { self.queue.write_buffer(g.zone.as_ref().unwrap(), r.start as u64 * 4, bytemuck::cast_slice(&s.zone[r.start as usize..r.end as usize])); }
    }

    /// Send only the vertices that changed.
    pub fn update(&self, g: &GpuMesh, s: &Sculpt, runs: &[std::ops::Range<u32>]) {
        for r in runs {
            let r = r.start as usize..r.end as usize;
            let part = vertices(&s.pos[r.clone()], &s.normals[r.clone()], Some(&s.mask[r.clone()]));
            self.queue.write_buffer(&g.vertices, r.start as u64 * 16, bytemuck::cast_slice(&part));
        }
    }

    fn upload_parts(&self, pos: &[Vec3], normals: &[Vec3], mask: Option<&[f32]>, tris: &[[u32; 3]]) -> GpuMesh {
        let vertices = vertices(pos, normals, mask);
        let buffer = |contents, usage| self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage });
        GpuMesh {
            zone: None,
            vertices: buffer(bytemuck::cast_slice(&vertices), self.uses(wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST)),
            indices: buffer(bytemuck::cast_slice(tris), self.uses(wgpu::BufferUsages::INDEX)),
            count: tris.len() as u32 * 3,
        }
    }

    pub fn target(&self, size: [u32; 2]) -> Target {
        let texture = |format, samples, usage| self.device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples,
            dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        use wgpu::TextureUsages as U;
        let color = texture(FORMAT, 1, U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC);
        Target {
            size, view: color.create_view(&Default::default()), color,
            msaa: texture(FORMAT, SAMPLES, U::RENDER_ATTACHMENT).create_view(&Default::default()),
            depth: texture(DEPTH, SAMPLES, U::RENDER_ATTACHMENT).create_view(&Default::default()),
            globals: self.buffer(size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM),
            objects: self.buffer(STRIDE * 64, wgpu::BufferUsages::UNIFORM),
            quads: self.buffer(12 * 6 * 3, wgpu::BufferUsages::VERTEX),
            lines: self.buffer(28 * 4096, wgpu::BufferUsages::VERTEX),
        }
    }

    fn buffer(&self, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    pub fn draw(&self, t: &mut Target, f: &Frame) {
        let v = |v: Vec3| v.extend(0.0).to_array();
        self.queue.write_buffer(&t.globals, 0, bytemuck::bytes_of(&Globals {
            view_proj: f.view_proj, vox: self.vox, right: v(f.axes[0]), up: v(f.axes[1]), back: v(f.axes[2]),
            size: [t.size[0] as f32, t.size[1] as f32, f.line_width, 0.0], window: [f.window.0, f.window.1, 0.0, 0.0], clip: f.clip.map(|c| c.to_array()),
        }));
        let global = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.global_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: t.globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.volume) },
        ] });
        let uniforms: Vec<_> = f.meshes.iter().map(|d| ObjectUniform { model: Mat4::from(d.pose), color: d.color, look: d.look, pad: [[0.0; 4]; 7] }).collect();
        let need = uniforms.len() as u64 * STRIDE;
        if need > t.objects.size() { t.objects = self.buffer(need * 2, wgpu::BufferUsages::UNIFORM); }
        self.queue.write_buffer(&t.objects, 0, bytemuck::cast_slice(&uniforms));
        let objects = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.object_layout, entries: &[wgpu::BindGroupEntry { binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &t.objects, offset: 0, size: std::num::NonZeroU64::new(STRIDE) }) }] });
        // Meshes whose edges are drawn by hand.
        let by_hand: Vec<Option<wgpu::BindGroup>> = f.meshes.iter().map(|d| {
            let (own, _, none) = self.pulled.as_ref().filter(|_| d.look.mode[2] > 0.0 && d.mesh.count > 0)?;
            Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: own, entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: d.mesh.indices.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: d.mesh.vertices.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: d.mesh.zone.as_ref().unwrap_or(none).as_entire_binding() },
            ] }))
        }).collect();
        let quads: Vec<Vec3> = f.quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        self.queue.write_buffer(&t.quads, 0, bytemuck::cast_slice(&quads));
        let all: Vec<Line> = f.deep_lines.iter().chain(f.lines).copied().collect();
        let need = size_of_val(&all[..]) as u64;
        if need > t.lines.size() { t.lines = self.buffer(need * 3 / 2 / 4 * 4, wgpu::BufferUsages::VERTEX); }
        self.queue.write_buffer(&t.lines, 0, bytemuck::cast_slice(&all));

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let [r, g, b] = f.background;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &t.msaa, depth_slice: None, resolve_target: Some(&t.view),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }), store: wgpu::StoreOp::Discard } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &t.depth, stencil_ops: None,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }) }),
                ..Default::default()
            });
            pass.set_bind_group(0, &global, &[]);
            let draw = |pass: &mut wgpu::RenderPass, k: usize, how: usize| {
                let m = f.meshes[k].mesh;
                if let (Some(b), Some((_, p, _))) = (&by_hand[k], &self.pulled) {
                    pass.set_pipeline(&p[how]);
                    pass.set_bind_group(1, &objects, &[k as u32 * STRIDE as u32]);
                    pass.set_bind_group(2, b, &[]);
                    pass.draw(0..m.count, 0..1);
                    return;
                }
                pass.set_pipeline(if m.zone.is_some() { &self.zone[how] } else { &self.mesh[how] });
                if let Some(z) = &m.zone { pass.set_vertex_buffer(1, z.slice(..)); }
                pass.set_bind_group(1, &objects, &[k as u32 * STRIDE as u32]);
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            };
            let shown = |clear: bool| (0..f.meshes.len()).filter(move |k| f.meshes[*k].mesh.count > 0 && (f.meshes[*k].color[3] < 0.999) == clear);
            for k in shown(false) { draw(&mut pass, k, 0); }
            if !quads.is_empty() {
                pass.set_pipeline(&self.slice);
                pass.set_vertex_buffer(0, t.quads.slice(..));
                pass.draw(0..quads.len() as u32, 0..1);
            }
            // Depth first, then colour: a transparent object shows its near face only, and what is behind it.
            for k in shown(true) { if f.meshes[k].look.mode[3] == 0.0 { draw(&mut pass, k, 1); } draw(&mut pass, k, 2); }
            let deep = f.deep_lines.len() as u32;
            for (pipeline, range) in [(&self.deep, 0..deep), (&self.line, deep..all.len() as u32)] {
                if range.is_empty() { continue; }
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, t.lines.slice(..));
                pass.draw(0..4, range);
            }
        }
        self.queue.submit([encoder.finish()]);
    }

    pub fn wait(&self) { self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap(); }

    pub fn pixels(&self, t: &Target) -> Vec<u8> {
        let [w, h] = t.size;
        let row = (4 * w).next_multiple_of(256);
        let out = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(t.color.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &out, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, t.color.size());
        self.queue.submit([e.finish()]);
        out.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.wait();
        let data = out.slice(..).get_mapped_range().unwrap();
        data.chunks(row as usize).flat_map(|r| r[..4 * w as usize].to_vec()).collect()
    }
}

fn vertices(pos: &[Vec3], normals: &[Vec3], mask: Option<&[f32]>) -> Vec<Vertex> {
    pos.iter().zip(normals).enumerate().map(|(i, (p, n))| {
        let q = (*n * 127.0).round();
        Vertex { pos: *p, normal: [q.x as i8, q.y as i8, q.z as i8, mask.map_or(0, |m| (m[i] * 127.0) as i8)] }
    }).collect()
}

/// Position inside the triangle, for the wireframe: Metal and Vulkan. DirectX 12 would need Microsoft's newer compiler: pulled.wgsl instead.
pub const FEATURES: wgpu::Features = wgpu::Features::SHADER_BARYCENTRICS;

/// What we use of what this graphics card offers. `--simple`: as if it offered nothing, to test that path.
pub fn features(adapter: &wgpu::Adapter) -> wgpu::Features {
    if std::env::args().any(|a| a == "--simple") { wgpu::Features::empty() } else { adapter.features() & FEATURES }
}

/// Can a vertex read a buffer? All but the oldest cards. Not trusted with OpenGL: a virtual machine's driver says yes and draws nothing.
pub fn storage(adapter: &wgpu::Adapter) -> bool { adapter.get_info().backend != wgpu::Backend::Gl && adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE) }

/// Without the position inside the triangle, each corner brings it (pulled.wgsl); failing that too, no wireframe.
fn shader(wire: bool, storage: bool) -> String {
    let s = include_str!("shader.wgsl");
    if wire { return s.into(); }
    let (input, body, field, start) = (", @builtin(barycentric) b: vec3<f32>", "    // Distance to the aimed point", "@location(4) world: vec3<f32> };", "    out.zone = 2.0;\n");
    assert!([input, body, field, start].iter().all(|t| s.matches(t).count() == 1));
    let s = s.replace(input, "").replace(body, &format!("    let b = in.bary;\n{body}")).replace(field, "@location(4) world: vec3<f32>, @location(5) bary: vec3<f32> };")
        .replace(start, &format!("{start}    out.bary = vec3(1.0);\n"));
    if storage { s + include_str!("pulled.wgsl") } else { s }
}

pub fn limits() -> wgpu::Limits {
    wgpu::Limits { max_texture_dimension_2d: 8192, max_buffer_size: 1 << 30, ..Default::default() }
}

pub fn png(size: [u32; 2], rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, size[0], size[1]);
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(rgba).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wireframe drawn by hand is the one the card helps with, opaque and see-through.
    #[test]
    fn wireframe_the_same_without_the_cards_help() {
        let ball = kernel::shapes::sphere(Vec3::ZERO, 10.0, 12);
        let view = kernel::glam::camera::rh::proj::directx::orthographic(-15.0, 15.0, -15.0, 15.0, -50.0, 50.0);
        let shot = |helped: bool, wire: f32, alpha: f32| {
            let g = Gpu::headless(helped);
            let mesh = g.upload(&ball, None);
            let d = Draw { mesh: &mesh, pose: Affine3A::IDENTITY, color: [0.8, 0.7, 0.5, alpha], look: Look { mode: [0.0, 0.0, wire, 0.0], ..Default::default() } };
            let mut t = g.target([300, 300]);
            g.draw(&mut t, &Frame { view_proj: view, axes: [Vec3::X, Vec3::Y, Vec3::Z], meshes: &[d], quads: &[], deep_lines: &[], lines: &[], clip: NO_CLIP, line_width: 3.0, window: (1.0, 0.0), background: [0.0; 3] });
            (g.can_wire(), g.pixels(&t))
        };
        let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 8).count() as f64 / a.len() as f64;
        for alpha in [1.0, 0.4] {
            let ((_, plain), (yes, helped), (also, alone)) = (shot(true, 0.0, alpha), shot(true, 1.0, alpha), shot(false, 1.0, alpha));
            assert!(yes && also);
            assert!(apart(&plain, &helped) > 0.02, "the edges must show: {}", apart(&plain, &helped));
            assert!(apart(&helped, &alone) < 0.002, "not the same edges: {}", apart(&helped, &alone));
        }
    }

    /// A see-through ball over an opaque one, a line behind and one always on top, and a section.
    #[test]
    fn drawn_without_a_window() {
        let g = Gpu::headless(true);
        let (small, large) = (g.upload(&kernel::shapes::sphere(Vec3::ZERO, 5.0, 20), None), g.upload(&kernel::shapes::sphere(Vec3::ZERO, 10.0, 20), None));
        let draw = |mesh, color| Draw { mesh, pose: Affine3A::IDENTITY, color, look: Look::default() };
        let line = |z: f32, color| Line { a: Vec3::new(-12.0, 0.0, z), b: Vec3::new(12.0, 0.0, z), color };
        let view = kernel::glam::camera::rh::proj::directx::orthographic(-15.0, 15.0, -15.0, 15.0, -50.0, 50.0);
        let mut t = g.target([300, 300]);
        let mut shot = |meshes: &[Draw], deep: &[Line], over: &[Line], clip| {
            g.draw(&mut t, &Frame { view_proj: view, axes: [Vec3::X, Vec3::Y, Vec3::Z], meshes, quads: &[], deep_lines: deep, lines: over, clip, line_width: 3.0, window: (1.0, 0.0), background: [0.0; 3] });
            let p = g.pixels(&t);
            move |x: usize, y: usize| { let i = 4 * (y * 300 + x); [p[i], p[i + 1], p[i + 2]] }
        };
        let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.3]);
        let p = shot(&[draw(&small, red), draw(&large, blue)], &[], &[], NO_CLIP);
        assert!(p(150, 150)[0] > 60 && p(150, 150)[2] > 20, "{:?}", p(150, 150)); // the red one shows through
        assert!(p(75, 150)[0] < 40 && p(75, 150)[2] > 20 && p(5, 5) == [0; 3]);
        let p = shot(&[draw(&large, red)], &[line(0.0, [0, 255, 0, 255])], &[], NO_CLIP);
        assert!(p(150, 150)[1] < 100 && p(35, 150)[1] > 200); // hidden by the ball, seen beside it
        let p = shot(&[draw(&large, red)], &[], &[line(0.0, [0, 255, 0, 255])], NO_CLIP);
        assert!(p(150, 150)[1] > 200);
        let p = shot(&[draw(&large, red)], &[], &[], [Vec4::new(1.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 0.0, 1.0)]);
        assert!(p(200, 120) == [0; 3] && p(110, 120)[0] > 60); // right half cut away
    }
}
