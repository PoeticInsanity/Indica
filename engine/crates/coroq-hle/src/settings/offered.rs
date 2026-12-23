// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::presentation::{antilag, framegen::xefg, upscale, upscale::ffx::Fsr4, upscale::refusal};
use serde_json::{Value, json};

fn entry(asked: bool, reason: Option<&str>, version: Option<String>) -> Value {
    if !asked {
        return json!({ "available": null, "reason": null, "reason_id": "not_asked", "version": null });
    }
    json!({
        "available": reason.is_none(),
        "reason": reason,
        "reason_id": reason.map(refusal::id_of),
        "version": if reason.is_none() { version } else { None },
    })
}

pub(super) fn upscalers(card: bool) -> Value {
    use upscale::dlss::{self, DLSS, FSR, XESS};
    let asked = card && !dlss::native_at_start();
    json!({
        "dlss": entry(asked, dlss::unavailable(DLSS), dlss::model_version()),
        "fsr": with_fsr4(
            entry(asked, dlss::unavailable(FSR), upscale::fsr::version()),
            asked.then(upscale::fsr::fsr4).as_ref()
        ),
        "xess": entry(asked, dlss::unavailable(XESS), upscale::xess::version()),
    })
}

fn with_fsr4(mut fsr: Value, fsr4: Option<&Fsr4>) -> Value {
    if let Some(o) = fsr.as_object_mut() {
        o.insert(
            "fsr4".into(),
            json!({
                "offered": fsr4.is_some_and(|f| f.offered),
                "light": fsr4.is_some_and(|f| f.light),
                "advised": fsr4.and_then(|f| f.advised),
                "served": fsr4.and_then(|f| f.served.clone()),
                "reason_id": fsr4.and_then(|f| f.reason_id),
            }),
        );
    }
    fsr
}

pub(super) fn anti_lag(card: bool) -> Value {
    if !card {
        return entry(false, None, None);
    }
    sdk_sample(antilag::state(), antilag::unavailable(), antilag::reporting())
}

fn sdk_sample(state: Option<antilag::State>, reason: Option<&str>, report: bool) -> Value {
    let probed = state != Some(antilag::State::Bypassed) && (state.is_some() || reason.is_some());
    let mut result = entry(probed, reason, None);
    if report && let Some(sample) = state {
        result["state"] = json!(sample.word());
    }
    result
}

pub(super) fn low_latency(card: bool) -> Value {
    use coroq_gpu::presentation::low_latency::{self, Row};
    let row = card.then(low_latency::row).flatten();
    let unarmed = match row {
        Some(Row::AntiLag) => low_latency::anti_lag_armed().err(),
        Some(Row::Xell) => low_latency::xell_armed().err(),
        _ => None,
    };
    let reason = (row == Some(Row::Xell)).then(low_latency::xell_unavailable).flatten();
    let mut value = low_latency_value(low_latency::one_row(), row, unarmed, reason);
    value["in_use"] = json!(low_latency::in_use().map(|now| json!({ "row": user(now.by), "boost": now.boost })));
    value
}

fn user(by: coroq_gpu::presentation::low_latency::By) -> &'static str {
    use coroq_gpu::presentation::low_latency::By;
    match by {
        By::Maker(row) => word(row),
        By::Coroq => "coroq",
    }
}

fn word(row: coroq_gpu::presentation::low_latency::Row) -> &'static str {
    use coroq_gpu::presentation::low_latency::Row;
    match row {
        Row::Reflex => "reflex",
        Row::AntiLag => "anti_lag",
        Row::Xell => "xell",
    }
}

fn low_latency_value(
    one_row: bool,
    row: Option<coroq_gpu::presentation::low_latency::Row>,
    unarmed: Option<coroq_gpu::presentation::low_latency::Unarmed>,
    reason: Option<&str>,
) -> Value {
    use coroq_gpu::presentation::low_latency::{Unarmed, assignment};
    json!({
        "one_row": one_row,
        "row": row.map(word),
        "armed": row.map(|_| unarmed.is_none()),
        "unarmed": unarmed.map(assignment),
        "on_request": unarmed.map(|u| matches!(u, Unarmed::OnRequest(_))),
        "reason": reason,
        "reason_id": reason.map(refusal::id_of),
    })
}

pub(super) fn xess_generation() -> Value {
    let most = xefg::offered();
    let why = xefg::unavailable();
    let mut e = entry(most.is_some() || why.is_some(), why, xefg::version());
    if let Some(o) = e.as_object_mut() {
        o.insert(
            "most".into(),
            most.filter(|_| why.is_none())
                .map(|n| format!("{}x", n + 1))
                .or_else(|| last_xess_most().filter(|_| why.is_none()).map(str::to_owned))
                .map_or(Value::Null, Value::String),
        );
    }
    e
}

fn last_xess_most() -> Option<&'static str> {
    static LAST: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    LAST.get_or_init(|| {
        let bytes = std::fs::read(super::capabilities::path()).ok()?;
        xess_most_of(&serde_json::from_slice(&bytes).ok()?).map(str::to_owned)
    })
    .as_deref()
}

fn xess_most_of(capabilities: &Value) -> Option<&str> {
    capabilities.pointer("/frame_generation/xess/most")?.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_xess_offered_at_its_last_start_is_read_back() {
        let said = |most: Value| json!({ "frame_generation": { "xess": { "available": null, "most": most } } });
        assert_eq!(xess_most_of(&said(json!("4x"))), Some("4x"));
        assert_eq!(xess_most_of(&said(Value::Null)), None);
        assert_eq!(xess_most_of(&json!({ "frame_generation": {} })), None);
    }
}
