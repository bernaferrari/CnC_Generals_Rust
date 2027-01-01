enable wgpu_ray_query;

@group(0) @binding(3) var blockers: acceleration_structure;

fn blocked(origin: vec3f, toward_sun: vec3f) -> bool {
    // Terminate at the first hit. All admitted triangles are opaque, so
    // traversal needs no candidate handling. Bias the start in world units
    // to avoid intersecting the surface reconstructed from depth.
    var query: ray_query;
    rayQueryInitialize(&query, blockers,
        RayDesc(RAY_FLAG_TERMINATE_ON_FIRST_HIT, 0xffu, 0.01, 1e30, origin, toward_sun));
    rayQueryProceed(&query);
    return rayQueryGetCommittedIntersection(&query).kind != RAY_QUERY_INTERSECTION_NONE;
}
