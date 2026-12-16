use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};
struct Client {
    process: Child,
    input: ChildStdin,
    out: BufReader<ChildStdout>,
    id: u64,
}
impl Client {
    fn new() -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_litedisplay"))
            .args(["mcp", "--demo"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let out = BufReader::new(process.stdout.take().unwrap());
        Self {
            process,
            input,
            out,
            id: 0,
        }
    }
    fn read(&mut self) -> Value {
        let mut s = String::new();
        assert!(self.out.read_line(&mut s).unwrap() > 0);
        serde_json::from_str(&s).unwrap()
    }
    fn send(&mut self, q: Value) {
        writeln!(self.input, "{q}").unwrap()
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        let r = self.read();
        assert_eq!(r["id"], self.id);
        r
    }
    fn init(&mut self) {
        let p = "2025-11-25";
        let init=self.rpc("initialize",json!({"protocolVersion":p,"capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
        assert_eq!(init["result"]["protocolVersion"], p);
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }
    fn tool(&mut self, name: &str, args: Value) -> Value {
        let r = self.rpc("tools/call", json!({"name":name,"arguments":args}));
        assert!(r.get("error").is_none(), "{r}");
        r["result"].clone()
    }
    fn data(&mut self, name: &str, args: Value) -> Value {
        let r = self.tool(name, args);
        assert_eq!(r["isError"], false, "{r}");
        r["structuredContent"].clone()
    }
    fn finish(mut self) {
        drop(self.input);
        assert!(self.process.wait().unwrap().success());
    }
}
#[test]
fn lifecycle_and_images() {
    let mut a = Client::new();
    assert_eq!(a.rpc("tools/list", json!({}))["error"]["code"], -32002);
    a.init();
    let list = a.rpc("tools/list", json!({}));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(a.data("display_diagnose", json!({}))["simulated"], true);
    let owned = a.data(
        "display_create",
        json!({"mode":"1280x720","extra_modes":["1728x972"]}),
    );
    let id = owned["lease_id"].clone();
    let change = a.data(
        "display_wait",
        json!({"lease_id":id,"condition":"change","timeout_ms":300}),
    );
    assert_eq!(change["outcome"], "changed");
    let stale = a.tool(
        "display_status",
        json!({"lease_id":id,"since":owned["revision"]}),
    );
    assert_eq!(stale["isError"], true);
    let t = a.tool(
        "display_capture",
        json!({"lease_id":id,"tiles":true,"since":owned["revision"]}),
    );
    assert_eq!(t["structuredContent"]["delivery"], "patch");
    let item = &t["content"][1];
    assert_eq!(item["type"], "image");
    assert_eq!(item["mimeType"], "image/png");
    let png = STANDARD.decode(item["data"].as_str().unwrap()).unwrap();
    let mut d = png::Decoder::new(png.as_slice()).read_info().unwrap();
    assert_eq!(d.info().width, 100);
    let mut rgb = vec![0; d.output_buffer_size()];
    d.next_frame(&mut rgb).unwrap();
    assert!(rgb.chunks_exact(3).all(|p| p == [255, 0, 0]));
    assert!(t["structuredContent"]["parts"][0].get("png").is_none());
    let same = a.data(
        "display_capture",
        json!({"lease_id":id,"since":change["revision"]}),
    );
    assert_eq!(same["delivery"], "unchanged");
    let scaled = a.data("display_capture", json!({"lease_id":id,"max_side":320}));
    assert_eq!(scaled["width"], 320);
    let timed = a.data(
        "display_wait",
        json!({"lease_id":id,"condition":"change","timeout_ms":25}),
    );
    assert_eq!(timed["outcome"], "timeout");
    let sized = a.data("display_resize", json!({"lease_id":id,"mode":"1728x972"}));
    assert_eq!(sized["mode"]["width"], 1728);
    assert_eq!(
        a.data("display_list", json!({}))["leases"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let mut b = Client::new();
    b.init();
    for op in ["display_release", "display_status", "display_capture"] {
        assert_eq!(
            b.tool(op, json!({"lease_id":id}))["structuredContent"]["error"],
            "UNKNOWN_LEASE"
        )
    }
    assert_eq!(
        a.data("display_release", json!({"lease_id":id}))["released"],
        true
    );
    assert_eq!(
        a.tool("display_capture", json!({"lease_id":id}))["isError"],
        true
    );
    a.finish();
    b.finish()
}
#[test]
fn invalid_inputs_and_capacity() {
    let mut a = Client::new();
    a.init();
    writeln!(a.input, "invalid").unwrap();
    assert_eq!(a.read()["error"]["code"], -32700);
    for params in [
        json!({"name":"display_capture","arguments":{"display":"DISPLAY1"}}),
        json!({"name":"display_create","arguments":{"scope":"desktop"}}),
        json!({"name":"display_wait","arguments":{"lease_id":"a","timeout_ms":90000,"condition":"stable"}}),
        json!({"name":"display_delete","arguments":{}}),
    ] {
        assert_eq!(a.rpc("tools/call", params)["error"]["code"], -32602)
    }
    for _ in 0..4 {
        a.data("display_create", json!({"mode":"800x600@30"}));
    }
    assert_eq!(
        a.tool("display_create", json!({}))["structuredContent"]["error"],
        "CAPACITY"
    );
    a.finish()
}
#[test]
fn cancel_long_wait() {
    let mut a = Client::new();
    a.init();
    let id = a.data("display_create", json!({}))["lease_id"].clone();
    a.send(json!({"jsonrpc":"2.0","method":"tools/call","id":"waiting","params":{"name":"display_wait","arguments":{"lease_id":id,"condition":"stable","timeout_ms":7000,"quiet_ms":6000}}}));
    std::thread::sleep(Duration::from_millis(120));
    let t = Instant::now();
    a.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"waiting"}}));
    assert_eq!(a.rpc("ping", json!({}))["result"], json!({}));
    assert!(t.elapsed() < Duration::from_secs(2));
    a.finish()
}

#[test]
fn disconnect_aborts_wait() {
    let mut a = Client::new();
    a.init();
    let id = a.data("display_create", json!({}))["lease_id"].clone();
    let status = a.data("display_status", json!({"lease_id":id}));
    assert!(status["server_process"]["private_bytes"].as_u64().unwrap() > 0);
    a.send(json!({"jsonrpc":"2.0","method":"tools/call","id":"long","params":{"name":"display_wait","arguments":{"lease_id":id,"condition":"stable","timeout_ms":5000,"quiet_ms":4500}}}));
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    a.finish();
    assert!(t.elapsed() < Duration::from_secs(2));
}
