//! Keyboard-layout-editor (KLE) raw data: an array of rows, each an array of key labels (strings) and property objects that
//! apply to the keys after them. The rules are those of kle-serial: the cursor moves along the row by each key's width, down
//! one unit at the end of a row, and `r`, `rx` and `ry` rotate the keys that follow about a point.
//!
//! The layout format has axis-aligned rectangles only, so a rotated key keeps its centre where the rotation put it and is
//! drawn as the largest axis-aligned rectangle of its own proportions that fits inside it, a little smaller still, so that
//! the neighbours of a rotated thumb cluster do not overlap as squares. It loses its angle.

use super::{Draft, DraftKey, Refusal, rect_from};
use crate::layout::Rect;
use serde_json::{Map, Value};

/// Where the next key goes, and the rotation in force.
#[derive(Default)]
struct Cursor {
    x: f64,
    y: f64,
    angle: f64,
    rx: f64,
    ry: f64,
}

/// What the properties say of the next key alone.
#[derive(Default)]
struct Next {
    w: Option<f64>,
    h: Option<f64>,
    x2: f64,
    y2: f64,
    w2: Option<f64>,
    h2: Option<f64>,
    decal: bool,
}

/// Whether two numbers from the file are the same one.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn bad(what: &str) -> Refusal {
    Refusal::Unreadable(format!("KLE: {what}"))
}

/// The number at `key`, `None` when absent, an error when it is not a number.
fn number(props: &Map<String, Value>, key: &str) -> Result<Option<f64>, Refusal> {
    match props.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| bad(&format!("\"{key}\" is not a number"))),
    }
}

pub(super) fn parse(value: &Value) -> Result<Draft, Refusal> {
    let Value::Array(rows) = value else {
        return Err(bad("not an array of rows"));
    };
    let mut name = String::new();
    let mut keys = Vec::new();
    let mut cursor = Cursor::default();
    for row in rows {
        match row {
            Value::Object(meta) => {
                if let Some(n) = meta.get("name").and_then(Value::as_str) {
                    n.trim().clone_into(&mut name);
                }
            }
            Value::Array(items) => {
                row_keys(items, &mut cursor, &mut keys)?;
                cursor.y += 1.0;
                cursor.x = cursor.rx;
            }
            _ => return Err(bad("a row is not an array")),
        }
    }
    if name.is_empty() {
        "Imported keyboard".clone_into(&mut name);
    }
    Ok(Draft { name, keys })
}

fn row_keys(items: &[Value], cursor: &mut Cursor, keys: &mut Vec<DraftKey>) -> Result<(), Refusal> {
    let mut next = Next::default();
    for (at, item) in items.iter().enumerate() {
        match item {
            Value::Object(props) => properties(props, at, cursor, &mut next)?,
            Value::String(label) => {
                let w = next.w.unwrap_or(1.0);
                let h = next.h.unwrap_or(1.0);
                if !next.decal {
                    keys.push(key(cursor, &next, label, w, h));
                }
                cursor.x += w;
                next = Next::default();
            }
            _ => return Err(bad("a key is neither a label nor properties")),
        }
    }
    Ok(())
}

fn properties(
    props: &Map<String, Value>,
    at: usize,
    cursor: &mut Cursor,
    next: &mut Next,
) -> Result<(), Refusal> {
    let get = |k: &str| number(props, k);
    let (r, rx, ry) = (get("r")?, get("rx")?, get("ry")?);
    if at > 0 && (r.is_some() || rx.is_some() || ry.is_some()) {
        return Err(bad("a rotation can only start a row"));
    }
    if let Some(r) = r {
        cursor.angle = r;
    }
    if let Some(rx) = rx {
        cursor.rx = rx;
        cursor.x = cursor.rx;
        cursor.y = cursor.ry;
    }
    if let Some(ry) = ry {
        cursor.ry = ry;
        cursor.x = cursor.rx;
        cursor.y = cursor.ry;
    }
    cursor.y += get("y")?.unwrap_or(0.0);
    cursor.x += get("x")?.unwrap_or(0.0);
    next.w = get("w")?.or(next.w);
    next.h = get("h")?.or(next.h);
    next.x2 = get("x2")?.unwrap_or(next.x2);
    next.y2 = get("y2")?.unwrap_or(next.y2);
    next.w2 = get("w2")?.or(next.w2);
    next.h2 = get("h2")?.or(next.h2);
    if let Some(Value::Bool(true)) = props.get("d") {
        next.decal = true;
    }
    Ok(())
}

fn key(cursor: &Cursor, next: &Next, label: &str, w: f64, h: f64) -> DraftKey {
    let (w2, h2) = (next.w2.unwrap_or(w), next.h2.unwrap_or(h));
    let stepped = !near(next.x2, 0.0) || !near(next.y2, 0.0) || !near(w2, w) || !near(h2, h);
    DraftKey {
        rect: place(cursor, cursor.x, cursor.y, w, h),
        extra: stepped.then(|| place(cursor, cursor.x + next.x2, cursor.y + next.y2, w2, h2)),
        legend: label
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default()
            .to_owned(),
    }
}

/// How much smaller than the largest fit a rotated key is drawn, so two keys that touch inside the rotation do not overlap
/// by a rounding.
const ROTATED_MARGIN: f64 = 0.98;

/// The rectangle at `x`, `y` of size `w` by `h` after the cursor's rotation: its centre turns about the rotation point, and
/// the rectangle shrinks to what fits inside the turned key.
fn place(cursor: &Cursor, x: f64, y: f64, w: f64, h: f64) -> Rect {
    if near(cursor.angle, 0.0) {
        return rect_from(x, y, w, h);
    }
    let (sin, cos) = cursor.angle.to_radians().sin_cos();
    let (dx, dy) = (x + w / 2.0 - cursor.rx, y + h / 2.0 - cursor.ry);
    let cx = cursor.rx + dx * cos - dy * sin;
    let cy = cursor.ry + dx * sin + dy * cos;
    // whole quarter turns only swap the sides; the rest of the angle is what the corners must clear. The corners of a
    // rectangle of the turned key's proportions, scaled by `fit` about the centre, lie inside the key.
    let quarters = (cursor.angle / 90.0).round();
    let (sin_rest, cos_rest) = (cursor.angle - quarters * 90.0).to_radians().sin_cos();
    let (sin_rest, cos_rest) = (sin_rest.abs(), cos_rest.abs());
    let (w, h) = if quarters.rem_euclid(2.0) > 0.5 {
        (h, w)
    } else {
        (w, h)
    };
    let fit =
        (w / (w * cos_rest + h * sin_rest)).min(h / (w * sin_rest + h * cos_rest)) * ROTATED_MARGIN;
    let (w, h) = (w * fit, h * fit);
    rect_from(cx - w / 2.0, cy - h / 2.0, w, h)
}
