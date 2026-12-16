use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};
fn demo() -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_litedisplay"))
        .args(["serve", "--demo"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}
#[test]
fn real_stdio_observations() {
    let mut child = demo();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut send = |mut q: Value| {
        q["v"] = json!(1);
        writeln!(&mut input, "{q}").unwrap();
        let mut s = String::new();
        output.read_line(&mut s).unwrap();
        serde_json::from_str::<Value>(&s).unwrap()
    };
    assert!(send(json!({"op":"open"}))["ok"] == true);
    let first = send(json!({"op":"observe"}));
    assert_eq!(first["data"]["delivery"], "baseline");
    let key = first["data"]["revision"].clone();
    let second = send(json!({"op":"observe","since":key,"padding":0}));
    assert_eq!(second["data"]["delivery"], "patch");
    assert_eq!(
        second["data"]["rect"],
        json!({"x":60,"y":40,"width":100,"height":50})
    );
    let png = STANDARD
        .decode(second["data"]["png"].as_str().unwrap())
        .unwrap();
    let mut r = png::Decoder::new(png.as_slice()).read_info().unwrap();
    let mut data = vec![0; r.output_buffer_size()];
    r.next_frame(&mut data).unwrap();
    assert!(data.chunks_exact(3).all(|p| p == [255, 0, 0]));
    let same = send(json!({"op":"observe","since":second["data"]["revision"]}));
    assert_eq!(same["data"]["delivery"], "unchanged");
    assert!(same["data"].get("png").is_none());
    assert_eq!(
        send(json!({"op":"check","since":key}))["error"],
        "STALE_OBSERVATION"
    );
    assert_eq!(
        send(json!({"op":"check","since":key,"rect":{"x":1,"y":0,"width":30,"height":20}}))["ok"],
        true
    );
    assert_eq!(
        send(json!({"op":"next","after":99999}))["error"],
        "BAD_SEQUENCE"
    );
    send(json!({"op":"png","width":60}));
    assert_eq!(send(json!({"op":"png","width":60}))["data"]["cached"], true);
    assert_eq!(send(json!({"op":"close"}))["ok"], true);
    send(json!({"op":"open"}));
    assert_eq!(
        send(json!({"op":"check","since":key}))["error"],
        "STALE_OBSERVATION"
    );
    drop(input);
    assert!(child.wait().unwrap().success())
}
#[test]
fn malformed_request_isolated() {
    let mut c = demo();
    let mut w = c.stdin.take().unwrap();
    writeln!(w, "not json\n{}", json!({"op":"caps","v":1})).unwrap();
    drop(w);
    let data = c.wait_with_output().unwrap();
    assert!(data.status.success());
    let reply = String::from_utf8(data.stdout).unwrap();
    let rows: Vec<Value> = reply
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows[0]["ok"], false);
    assert_eq!(rows[1]["ok"], true)
}
#[test]
fn tiles_and_watch_have_independent_cursors() {
    let mut child = demo();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut call = |mut q: Value| {
        q["v"] = json!(1);
        writeln!(&mut input, "{q}").unwrap();
        let mut s = String::new();
        output.read_line(&mut s).unwrap();
        serde_json::from_str::<Value>(&s).unwrap()
    };
    call(json!({"op":"open"}));
    let a = call(json!({"op":"tiles"}));
    let b = call(json!({"op":"tiles","since":a["data"]["revision"]}));
    assert_eq!(a["data"]["delivery"], "baseline");
    assert_eq!(b["data"]["delivery"], "patch");
    assert_eq!(b["data"]["parts"][0]["rect"]["width"], 100);
    let c = call(json!({"op":"tiles","since":b["data"]["revision"]}));
    assert_eq!(c["data"]["parts"], json!([]));
    assert_eq!(
        call(json!({"op":"watch","watch":{"require_change":true},"timeout_ms":60}))["data"]["watch"]
            ["outcome"],
        "no_change"
    );
    assert_eq!(
        call(json!({"op":"watch","watch":{"quiet_ms":12}}))["data"]["watch"]["outcome"],
        "quiet"
    );
    assert_eq!(
        call(json!({"op":"resize","mode":1}))["error"],
        "UNSUPPORTED"
    );
    assert_eq!(call(json!({"op":"tiles","max_parts":0}))["ok"], false);
    drop(input);
    assert!(child.wait().unwrap().success())
}
