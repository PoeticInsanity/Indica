// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::{Container, FourCC};

pub(super) fn guard_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_REPLACE_SIG_GUARD")
            .map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        tracing::info!(
            on,
            "shader replacements: a graphics replacement whose inter-stage signature (OSG1/ISG1/PSG1) differs from \
             its translation's in a component type or mask is refused (COROQ_REPLACE_SIG_GUARD)"
        );
        on
    })
}

struct Row {
    name: String,
    index: u32,
    system: u32,
    register: u32,
    mask: u8,
    component: u32,
}

fn word(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn rows(dxil: &[u8], fourcc: FourCC) -> Option<Vec<Row>> {
    let c = Container::parse(dxil).ok()?;
    let Some(part) = c.part(fourcc) else {
        return Some(Vec::new());
    };
    let d = part.data;
    let count = word(d, 0)? as usize;
    let base = word(d, 4)? as usize;
    let end = count.checked_mul(32).and_then(|bytes| base.checked_add(bytes))?;
    if end > d.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = base + 32 * i;
        let name_at = word(d, at + 4)? as usize;
        let register = word(d, at + 20)?;
        if register == u32::MAX {
            continue;
        }
        let name = d.get(name_at..).map_or_else(String::new, |rest| {
            let len = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            String::from_utf8_lossy(&rest[..len]).into_owned()
        });
        out.push(Row {
            name,
            index: word(d, at + 8)?,
            system: word(d, at + 12)?,
            component: word(d, at + 16)?,
            register,
            mask: d[at + 24],
        });
    }
    Some(out)
}

fn same_semantic(a: &Row, b: &Row) -> bool {
    if a.system != 0 || b.system != 0 {
        return a.system == b.system && a.index == b.index;
    }
    !a.name.is_empty() && !b.name.is_empty() && a.name.eq_ignore_ascii_case(&b.name) && a.index == b.index
}

pub(super) fn compatible(stage: &str, translated: &[u8], replacement: &[u8]) -> bool {
    let parts: &[FourCC] = match stage {
        "vertex" | "mesh" => &[FourCC::OSG1, FourCC::PSG1],
        "pixel" => &[FourCC::ISG1, FourCC::PSG1],
        _ => return true,
    };
    if translated.is_empty() {
        return true;
    }
    for &fourcc in parts {
        let Some(ours) = rows(translated, fourcc) else {
            tracing::warn!(stage, "shader replacements: the translation's signature does not read, not checked");
            continue;
        };
        let Some(theirs) = rows(replacement, fourcc) else {
            return false;
        };
        for a in &ours {
            let mut named = false;
            for b in theirs.iter().filter(|b| same_semantic(a, b)) {
                named = true;
                if a.component != b.component || a.mask != b.mask {
                    return false;
                }
            }
            if !named
                && theirs.iter().any(|b| a.register == b.register && a.mask & b.mask != 0 && a.component != b.component)
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn link(producer: &[u8], consumer: &[u8], mesh: bool) -> bool {
    let (Some(outputs), Some(primitives), Some(inputs)) =
        (rows(producer, FourCC::OSG1), rows(producer, FourCC::PSG1), rows(consumer, FourCC::ISG1))
    else {
        return false;
    };
    let mesh = mesh || !primitives.is_empty();
    let outs: Vec<&Row> = outputs.iter().chain(&primitives).collect();
    for a in &inputs {
        let mut named = false;
        for b in outs.iter().filter(|b| same_semantic(a, b)) {
            named = true;
            if a.component != b.component || a.mask & !b.mask != 0 {
                return false;
            }
        }
        if !mesh
            && !named
            && outs.iter().any(|b| a.register == b.register && a.mask & b.mask != 0 && a.component != b.component)
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(fourcc: [u8; 4], component: u32, mask: u8) -> Vec<u8> {
        let mut part = Vec::new();
        part.extend_from_slice(&1u32.to_le_bytes());
        part.extend_from_slice(&8u32.to_le_bytes());
        let row_at = part.len();
        part.resize(row_at + 32, 0);
        let name_at = part.len() as u32;
        part.extend_from_slice(b"TEXCOORD\0");
        part[row_at + 4..row_at + 8].copy_from_slice(&name_at.to_le_bytes());
        part[row_at + 16..row_at + 20].copy_from_slice(&component.to_le_bytes());
        part[row_at + 24] = mask;
        let header = 32 + 4;
        let total = header + 8 + part.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"DXBC");
        out.extend_from_slice(&[0; 16]);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(header as u32).to_le_bytes());
        out.extend_from_slice(&fourcc);
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(&part);
        out
    }

    #[test]
    fn types_and_masks_must_match() {
        let uint = container(*b"OSG1", 1, 0xf);
        let float = container(*b"OSG1", 3, 0xf);
        let narrow = container(*b"OSG1", 1, 0x3);
        assert!(compatible("mesh", &uint, &uint));
        assert!(!compatible("mesh", &uint, &float));
        assert!(!compatible("vertex", &uint, &narrow));
        assert!(compatible("compute", &uint, &float));
        assert!(compatible("mesh", &[], &float));
        let input = container(*b"ISG1", 3, 0xf);
        assert!(compatible("pixel", &input, &input));
        assert!(!compatible("pixel", &input, &container(*b"ISG1", 2, 0xf)));
    }

    #[test]
    fn stages_link_on_types_and_covered_channels() {
        let uint = container(*b"OSG1", 1, 0xf);
        let float = container(*b"OSG1", 3, 0xf);
        let narrow = container(*b"OSG1", 1, 0x3);
        let input = container(*b"ISG1", 1, 0xf);
        assert!(link(&uint, &input, false));
        assert!(!link(&float, &input, false));
        assert!(!link(&narrow, &input, false));
        let small = container(*b"ISG1", 1, 0x3);
        assert!(link(&uint, &small, false));
        assert!(link(&narrow, &small, true));
        assert!(!link(b"not a container", &input, false));
    }
}
