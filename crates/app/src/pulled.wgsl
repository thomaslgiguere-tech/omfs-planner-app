
// The wireframe where the graphics card does not give the position inside a triangle: each corner is read by hand,
// three per triangle, and carries its own.
@group(2) @binding(0) var<storage, read> corners: array<u32>;
@group(2) @binding(1) var<storage, read> points: array<u32>;
@group(2) @binding(2) var<storage, read> zones: array<f32>;

@vertex fn pulled_vs(@builtin(vertex_index) i: u32) -> MeshOut {
    let v = corners[i];
    let p = vec3(bitcast<f32>(points[4u * v]), bitcast<f32>(points[4u * v + 1u]), bitcast<f32>(points[4u * v + 2u]));
    var out = mesh_out(p, unpack4x8snorm(points[4u * v + 3u]));
    if (arrayLength(&zones) > 1u) { out.zone = zones[v]; }
    let k = i % 3u;
    out.bary = vec3(f32(k == 0u), f32(k == 1u), f32(k == 2u));
    return out;
}
