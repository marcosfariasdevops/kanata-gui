//! QMK's `info.json`: `layouts` maps a layout's name to `{"layout": [{"x", "y", "w", "h", "label", "matrix"}]}`, positions
//! in key units with the origin at the top left. The matrix positions say nothing about evdev codes and are not read.

use super::{Draft, DraftKey, Refusal, rect_from};
use serde::Deserialize;
use serde_json::Value;

fn one() -> f64 {
    1.0
}

#[derive(Deserialize)]
struct QmkKey {
    x: f64,
    y: f64,
    #[serde(default = "one")]
    w: f64,
    #[serde(default = "one")]
    h: f64,
    #[serde(default)]
    label: Option<String>,
}

pub(super) fn layout_names(value: &Value) -> Result<Vec<String>, Refusal> {
    let layouts = value
        .get("layouts")
        .and_then(Value::as_object)
        .ok_or_else(|| Refusal::Unreadable("QMK: no \"layouts\" object".to_owned()))?;
    let mut names: Vec<String> = layouts.keys().cloned().collect();
    names.sort();
    Ok(names)
}

pub(super) fn parse(value: &Value, wanted: Option<&str>) -> Result<Draft, Refusal> {
    let available = layout_names(value)?;
    let chosen = match (wanted, available.as_slice()) {
        (Some(name), _) => {
            if !available.iter().any(|a| a == name) {
                return Err(Refusal::NoSuchLayout {
                    name: name.to_owned(),
                    available,
                });
            }
            name.to_owned()
        }
        (None, [only]) => only.clone(),
        (None, _) => return Err(Refusal::ChooseLayout(available)),
    };
    let keys: Vec<QmkKey> = value
        .get("layouts")
        .and_then(|l| l.get(&chosen))
        .and_then(|l| l.get("layout"))
        .cloned()
        .ok_or_else(|| Refusal::Unreadable(format!("QMK: layout {chosen} has no \"layout\" list")))
        .and_then(|keys| {
            serde_json::from_value(keys).map_err(|e| Refusal::Unreadable(format!("QMK: {e}")))
        })?;
    let name = value
        .get("keyboard_name")
        .and_then(Value::as_str)
        .map_or_else(|| "Imported keyboard".to_owned(), |n| n.trim().to_owned());
    Ok(Draft {
        name,
        keys: keys
            .into_iter()
            .map(|k| DraftKey {
                rect: rect_from(k.x, k.y, k.w, k.h),
                extra: None,
                legend: k.label.unwrap_or_default().trim().to_owned(),
            })
            .collect(),
    })
}
