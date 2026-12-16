use serde_json::{Value, json};

fn number(min: u64, max: u64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}
fn string(desc: &str) -> Value {
    json!({"type":"string","description":desc,"minLength":1,"maxLength":128})
}
fn array(items: Value, n: u64) -> Value {
    json!({"type":"array","items":items,"maxItems":n})
}
fn rect() -> Value {
    json!({"type":"object","description":"Physical pixels on this lease. Right and bottom are exclusive.",
    "properties":{"x":number(0,4095),"y":number(0,4095),"width":number(1,4096),"height":number(1,4096)},
    "required":["x","y","width","height"],"additionalProperties":false})
}
pub fn tools() -> Value {
    let lease = string("Opaque lease_id from display_create in this connection");
    let mode = string("WIDTHxHEIGHT@HZ or WIDTHxHEIGHT, e.g. 1280x720@60");
    let since =
        string("Revision from the last successfully consumed result in this same crop and scale");
    let timeout = number(1, 30000);
    let mut all = vec![];
    let mut add = |name: &str,
                   description: &str,
                   props: Value,
                   required: &[&str],
                   read: bool,
                   destructive: bool| {
        all.push(json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":read,"destructiveHint":destructive,"idempotentHint":false,"openWorldHint":false}}))
    };
    add(
        "display_list",
        "List display geometry and this connection's leases. Only a lease_id can be used with other tools.",
        json!({}),
        &[],
        true,
        false,
    );
    add(
        "display_create",
        "Allocate an extended work screen and wait for its first frame. This changes Windows topology. Default 1280x720@60. Release when done.",
        json!({
            "mode":mode,"extra_modes":array(mode.clone(),8),"timeout_ms":timeout
        }),
        &[],
        false,
        false,
    );
    add(
        "display_resize",
        "Change an owned screen to a preset or an advertised custom mode. Discard previous pixels and coordinates.",
        json!({"lease_id":lease,"mode":mode,"timeout_ms":timeout}),
        &["lease_id", "mode"],
        false,
        true,
    );
    add(
        "display_capture",
        "Return visible work-screen PNG pixels. For incremental output pass since. A patch replaces rect. tiles=true returns ordered non-scaled parts. Omit since for a fresh baseline.",
        json!({
            "lease_id":lease,"rect":rect(),"since":since,"max_side":number(0,4096),"padding":number(0,4096),"tiles":{"type":"boolean"},"max_parts":number(1,32),"timeout_ms":timeout
        }),
        &["lease_id"],
        true,
        false,
    );
    add(
        "display_wait",
        "Wait for change, stability, or change then stability in a region. Check outcome and verify the task separately. Default timeout 3 seconds.",
        json!({
            "lease_id":lease,"condition":{"type":"string","enum":["change","stable","change_then_stable"]},
            "rect":rect(),"since":since,"ignore":array(rect(),64),"learn_animation":{"type":"boolean"},
            "tolerance":number(0,254),"max_changed_pixels":number(0,8847360),"max_changed_bp":number(0,9999),
            "quiet_ms":number(1,30000),"timeout_ms":timeout
        }),
        &["lease_id", "condition"],
        true,
        false,
    );
    add(
        "display_status",
        "Inspect cached health, payload counters and layout, or check whether a previous revision remains valid within rect by supplying since.",
        json!({
            "lease_id":lease,"since":since,"rect":rect()
        }),
        &["lease_id"],
        true,
        false,
    );
    add(
        "display_release",
        "Release only the specified lease. Restore application windows first.",
        json!({"lease_id":lease}),
        &["lease_id"],
        false,
        true,
    );
    add(
        "display_diagnose",
        "Report driver interface, supported modes, ABI and connection limits without taking a screenshot or installing software.",
        json!({}),
        &[],
        true,
        false,
    );
    Value::Array(all)
}
pub fn valid(v: &Value, s: &Value) -> bool {
    if let Some(allowed) = s["enum"].as_array()
        && !allowed.contains(v)
    {
        return false;
    }
    match s["type"].as_str() {
        Some("object") => v.as_object().is_some_and(|obj| {
            s["required"]
                .as_array()
                .is_some_and(|keys| keys.iter().all(|k| obj.contains_key(k.as_str().unwrap())))
                && obj
                    .iter()
                    .all(|(k, x)| s["properties"].get(k).is_some_and(|prop| valid(x, prop)))
        }),
        Some("integer") => v.as_u64().is_some_and(|n| {
            n >= s["minimum"].as_u64().unwrap() && n <= s["maximum"].as_u64().unwrap()
        }),
        Some("boolean") => v.is_boolean(),
        Some("string") => v
            .as_str()
            .is_some_and(|x| !x.trim().is_empty() && x.len() <= 128),
        Some("array") => v.as_array().is_some_and(|a| {
            a.len() <= s["maxItems"].as_u64().unwrap() as usize
                && a.iter().all(|x| valid(x, &s["items"]))
        }),
        _ => false,
    }
}
