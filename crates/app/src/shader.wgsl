struct Globals {
    view_proj: mat4x4<f32>,
    // world -> voxel
    vox0: vec4<f32>, vox1: vec4<f32>, vox2: vec4<f32>, vox3: vec4<f32>,
    right: vec4<f32>, up: vec4<f32>, back: vec4<f32>,
    size: vec4<f32>,   // target size in pixels, line width, unused
    window: vec4<f32>, // window, level, unused, unused
    // Section: what is beyond either plane is not drawn (normal, distance).
    clip0: vec4<f32>, clip1: vec4<f32>,
};
struct Object { model: mat4x4<f32>, color: vec4<f32>, ball: vec4<f32>, tint: vec4<f32>, mode: vec4<f32>, paint: vec4<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var volume: texture_3d<i32>;
@group(1) @binding(0) var<uniform> o: Object;

struct MeshOut { @builtin(position) pos: vec4<f32>, @location(0) normal: vec3<f32>, @location(1) mask: f32, @location(2) local: vec3<f32>, @location(3) zone: f32, @location(4) world: vec3<f32> };

fn mesh_out(p: vec3<f32>, n: vec4<f32>) -> MeshOut {
    var out: MeshOut;
    out.world = (o.model * vec4(p, 1.0)).xyz;
    out.pos = g.view_proj * vec4(out.world, 1.0);
    let w = (o.model * vec4(n.xyz, 0.0)).xyz;
    out.normal = vec3(dot(w, g.right.xyz), dot(w, g.up.xyz), dot(w, g.back.xyz));
    out.mask = n.w;
    out.local = p;
    out.zone = 2.0;
    return out;
}

@vertex fn mesh_vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>) -> MeshOut { return mesh_out(p, n); }

@vertex fn zone_vs(@location(0) p: vec3<f32>, @location(1) n: vec4<f32>, @location(2) zone: f32) -> MeshOut {
    var out = mesh_out(p, n);
    out.zone = zone;
    return out;
}

@fragment fn mesh_fs(in: MeshOut, @builtin(front_facing) front: bool, @builtin(barycentric) b: vec3<f32>) -> @location(0) vec4<f32> {
    // Distance to the aimed point, as a part of the radius; how many of it per pixel.
    let ball = length(in.local - o.ball.xyz) / max(o.ball.w, 1e-6);
    let d = select(select(2.0, ball, o.mode.x == 1.0), in.zone, o.mode.x == 2.0);
    let dw = max(fwidth(d), 1e-6);
    // Fine: on Metal the ordinary derivative of this built-in is zero.
    let bw = max(fwidthFine(b), vec3(1e-6));
    if (dot(in.world, g.clip0.xyz) > g.clip0.w || dot(in.world, g.clip1.xyz) > g.clip1.w) { discard; }
    var n = normalize(in.normal);
    if (!front) { n = -n; }
    // Three soft lights fixed to the view, like Blender's Solid mode.
    let key = max(dot(n, normalize(vec3(-0.35, 0.55, 0.75))), 0.0);
    let fill = max(dot(n, normalize(vec3(0.75, 0.05, 0.45))), 0.0);
    let rim = max(dot(n, normalize(vec3(0.1, -0.8, 0.3))), 0.0);
    let spec = pow(max(dot(n, normalize(vec3(-0.18, 0.30, 0.95))), 0.0), 40.0);
    var c = o.color.rgb * (0.16 + 0.66 * key + 0.24 * fill + 0.10 * rim) + 0.10 * spec;
    // Protected from the brushes = dark, like Blender; a painted zone = its own colour.
    c = select(c * (1.0 - 0.6 * in.mask), mix(c, o.paint.rgb * (0.25 + 0.75 * key), 0.8 * in.mask), o.paint.a > 0.0);
    if (o.mode.w > 0.0) { c = o.color.rgb; } // flat: planes, caps
    else if (!front) { c *= 0.6; }
    if (o.mode.z > 0.0) {
        // Edges about one pixel wide, dots on the vertices once triangles are large; both fade when too small to read.
        let size = 1.0 / max(bw.x, max(bw.y, bw.z));
        let edge = min(b.x / bw.x, min(b.y / bw.y, b.z / bw.z));
        let corner = min((1.0 - b.x) / bw.x, min((1.0 - b.y) / bw.y, (1.0 - b.z) / bw.z));
        c = mix(c, vec3(0.05, 0.07, 0.10), 0.65 * (1.0 - smoothstep(0.4, 1.4, edge)) * smoothstep(3.0, 12.0, size));
        c = mix(c, vec3(0.02, 0.02, 0.03), (1.0 - smoothstep(3.0, 4.0, corner)) * smoothstep(14.0, 24.0, size));
    }
    // Brush region: coloured as strongly as it will act, with its edge drawn on the surface.
    let p = clamp(1.0 - (d - o.mode.y) / max(1.0 - o.mode.y, 1e-6), 0.0, 1.0);
    c = mix(c, o.tint.rgb, p * p * (3.0 - 2.0 * p) * (1.0 - in.mask) * (0.12 + 0.6 * o.tint.w));
    let ring = 1.0 - smoothstep(1.0, 2.0, abs(d - 1.0) / dw);
    c = mix(c, vec3(1.0), 0.9 * ring * f32(d < 1.2));
    return vec4(min(c, vec3(1.0)), o.color.a);
}

struct SliceOut { @builtin(position) pos: vec4<f32>, @location(0) world: vec3<f32> };

@vertex fn slice_vs(@location(0) p: vec3<f32>) -> SliceOut {
    return SliceOut(g.view_proj * vec4(p, 1.0), p);
}

@fragment fn depth_fs(in: MeshOut) {
    if (dot(in.world, g.clip0.xyz) > g.clip0.w || dot(in.world, g.clip1.xyz) > g.clip1.w) { discard; }
}

@fragment fn slice_fs(in: SliceOut) -> @location(0) vec4<f32> {
    let v = g.vox0.xyz * in.world.x + g.vox1.xyz * in.world.y + g.vox2.xyz * in.world.z + g.vox3.xyz;
    let top = vec3<f32>(textureDimensions(volume)) - 1.0;
    if (any(v < vec3(-0.5)) || any(v > top + 0.5)) { discard; }
    let c = clamp(v, vec3(0.0), top);
    let b = floor(c);
    let f = c - b;
    var gray = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let d = vec3<f32>(f32(k & 1u), f32((k >> 1u) & 1u), f32((k >> 2u) & 1u));
        let w = mix(1.0 - f, f, d);
        gray += w.x * w.y * w.z * f32(textureLoad(volume, vec3<i32>(min(b + d, top)), 0).r);
    }
    let l = clamp((gray - g.window.y) / g.window.x + 0.5, 0.0, 1.0);
    return vec4(l, l, l, 1.0);
}

struct LineOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32> };

fn line_out(i: u32, a: vec3<f32>, b: vec3<f32>, color: vec4<f32>) -> LineOut {
    let pa = g.view_proj * vec4(a, 1.0);
    let pb = g.view_proj * vec4(b, 1.0);
    var d = (pb.xy / pb.w - pa.xy / pa.w) * g.size.xy;
    let len = length(d);
    d = select(vec2(1.0, 0.0), d / len, len > 1e-6);
    let end = f32(i & 1u);
    let side = f32((i >> 1u) & 1u) * 2.0 - 1.0;
    let off = (vec2(-d.y, d.x) * side + d * (end * 2.0 - 1.0) * 0.5) * g.size.z / g.size.xy;
    let p = mix(pa / pa.w, pb / pb.w, end);
    return LineOut(vec4(p.xy + off, 0.0, 1.0), color);
}

@vertex fn line_vs(@builtin(vertex_index) i: u32, @location(0) a: vec3<f32>, @location(1) b: vec3<f32>, @location(2) color: vec4<f32>) -> LineOut { return line_out(i, a, b, color); }

/// The same, hidden by what is in front; pulled a little towards the eye so a line on a surface shows whole.
@vertex fn deep_vs(@builtin(vertex_index) i: u32, @location(0) a: vec3<f32>, @location(1) b: vec3<f32>, @location(2) color: vec4<f32>) -> LineOut {
    var out = line_out(i, a, b, color);
    let p = g.view_proj * vec4(select(a, b, (i & 1u) == 1u), 1.0);
    out.pos = vec4(out.pos.xy * p.w, p.z - 0.0015 * p.w, p.w);
    return out;
}

@fragment fn line_fs(in: LineOut) -> @location(0) vec4<f32> { return in.color; }
