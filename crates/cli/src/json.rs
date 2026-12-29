//! The reports as JSON. Sizes are bytes.

use blendweigh_engine::advice;
use blendweigh_engine::diff::Change;
use blendweigh_engine::kinds::Kind;
use blendweigh_engine::{Item, Report};
use serde_json::{Value, json};

fn kind(k: Kind) -> Value {
    json!({ "code": k.code(), "name": k.name() })
}

fn short(i: &Item) -> Value {
    json!({ "type": i.kind.code(), "name": i.name })
}

pub fn item(r: &Report, n: usize) -> Value {
    let i = &r.items[n];
    let near = |v: &[u32]| v.iter().map(|u| short(&r.items[*u as usize])).collect::<Vec<_>>();
    let mut out = json!({
        "type": kind(i.kind),
        "name": i.name,
        "bytes": i.bytes,
        "share": r.share(i.bytes),
        "on_disk": i.on_disk.round() as u64,
        "state": i.state,
        "fake_user": i.fake_user,
        "asset": i.asset,
        "blocks": i.blocks,
        "numbers": i.numbers,
        "parts": i.parts,
        "uses": near(&i.uses),
        "used_by": near(&i.used_by),
    });
    let mut put = |k: &str, v: Value| {
        out[k] = v;
    };
    if let Some(l) = &i.library {
        put("library", json!(l));
    }
    if !i.packed.is_empty() {
        put("packed", json!(i.packed));
    }
    if !i.links.is_empty() {
        put("links", json!(i.links));
    }
    if !i.repeats.is_empty() {
        put("repeats", json!(i.repeats));
    }
    if let Some(c) = i.copy_of {
        put("copy_of", short(&r.items[c as usize]));
    }
    let tips = advice::for_item(r, n);
    if !tips.is_empty() {
        put("tips", json!(tips));
    }
    out
}

/// Without the items
pub fn head(r: &Report) -> Value {
    let missing: Vec<_> = r.missing().map(|(i, l)| json!({ "path": l.path, "what": l.what, "item": short(i) })).collect();
    json!({
        "path": r.path.display().to_string(),
        "on_disk": r.on_disk,
        "inside": r.inside,
        "compression": r.packing,
        "blender": r.version,
        "unused": r.spare(),
        "missing": missing,
        "problems": r.problems,
    })
}

pub fn report(r: &Report, items: &[usize]) -> Value {
    let mut out = head(r);
    out["item_sizes_on_disk"] = json!(if r.exact() { "exact" } else { "estimate" });
    out["tips"] = json!(advice::for_file(r));
    out["items"] = items.iter().map(|i| item(r, *i)).collect();
    out
}

pub fn change(c: &Change) -> Value {
    let mut out = json!({ "type": kind(c.kind), "name": c.name, "change": c.what, "before": c.before, "after": c.after, "by": c.by() });
    if let Some((what, a, b)) = &c.most {
        out["most"] = json!({ "what": what, "before": a, "after": b });
    }
    out
}
