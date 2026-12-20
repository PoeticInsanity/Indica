// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later. (NEAT commits 1805346, 9a8858e, 1d3b8cb.)

struct FacingFast {
    bool exact;
    bool hit;
    float t;
    uint front;
};

uint facing_min(uint f, float t) {
    uint o = f | asuint(t);
    return ((o & 0x7FFFFFFFu) == 0u) ? o : asuint(min(asfloat(f), t));
}

float facing_band_end(float x, uint f0, float tmax) {
    return (x <= asfloat(f0)) ? min(x, tmax) : 0.0f;
}

FacingFast facing_walk_needed() {
    FacingFast r;
    r.exact = false;
    r.hit = false;
    r.t = 0.0f;
    r.front = 0u;
    return r;
}

FacingFast facing_fast(RaytracingAccelerationStructure s, float3 o, float3 d, float tmax, uint f0,
                       bool keep_front, float band_end, bool front_on_miss) {
#ifdef KELVAROQ_CUT_FACING_WALK
    return facing_walk_needed();
#else
    FacingFast r;
    r.exact = true;
    r.hit = false;
    r.t = tmax;
    r.front = f0;
    if (!isfinite(tmax) || tmax <= 0.0f) {
        r.exact = false;
        return r;
    }
    {
        RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> q;
        RayDesc ray = { o, 0.0f, d, tmax };
        q.TraceRayInline(s, RAY_FLAG_NONE, 0xFFu, ray);
        q.Proceed();
        [branch]
        if (q.CommittedStatus() == COMMITTED_TRIANGLE_HIT) {
            float t1 = q.CommittedRayT();
            if (q.CommittedTriangleFrontFace() || (asuint(t1) - 0x00800000u) >= 0x7f000000u || t1 > tmax) {
                r.exact = false;
                return r;
            }
            r.hit = true;
            r.t = t1;
        }
    }
    [branch]
    if (!keep_front || (!r.hit && !front_on_miss)) {
        return r;
    }
    float t2max = r.hit
        ? min(max(asfloat(asuint(r.t) + 1u), (band_end > 0.0f) ? band_end : 0.0f), tmax)
        : tmax;
    {
        RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> q;
        RayDesc ray = { o, 0.0f, d, t2max };
        q.TraceRayInline(s, RAY_FLAG_NONE, 0xFFu, ray);
        q.Proceed();
        [branch]
        if (q.CommittedStatus() == COMMITTED_TRIANGLE_HIT) {
            float t2 = q.CommittedRayT();
            if (!q.CommittedTriangleFrontFace() || !isfinite(t2) || t2 < 0.0f || t2 > t2max || (r.hit && t2 >= r.t)) {
                r.exact = false;
                return r;
            }
            r.front = facing_min(f0, t2);
        }
    }
    return r;
#endif
}

bool facing_walks(bool traced, FacingFast ff) {
    return traced && !ff.exact;
}

uint facing_front0(FacingFast ff, uint f0) {
    return ff.exact ? ff.front : f0;
}
