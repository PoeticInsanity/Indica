// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const HALF_MAX: f32 = 65504.0;

pub(super) fn curve() -> String {
    format!(
        r#"
float3 kv_clean(float3 c) {{
    return float3(c.r > 0.0 ? min(c.r, {HALF_MAX:?}) : 0.0, c.g > 0.0 ? min(c.g, {HALF_MAX:?}) : 0.0, c.b > 0.0 ? min(c.b, {HALF_MAX:?}) : 0.0);
}}
float kv_max3(float3 c) {{ return max(c.r, max(c.g, c.b)); }}
float3 kv_to(float3 c, float m) {{
    float tm = sqrt(log2(1.0 + m) * (1.0 / 16.0));
    return m > 0.0 ? c * (tm / m) : float3(0.0, 0.0, 0.0);
}}
float3 kv_back(float3 t, float peak) {{
    t = max(t, 0.0);
    float tm = kv_max3(t);
    float u = min(tm, 1.0);
    float m = min(min(exp2(u * u * 16.0) - 1.0, peak * 1.25 + 0.25), {HALF_MAX:?});
    return tm > 1e-7 ? t * (m / max(tm, 1e-7)) : float3(0.0, 0.0, 0.0);
}}
"#
    )
}
