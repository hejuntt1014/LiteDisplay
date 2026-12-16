use crate::ipc::{self, Session};
use litedisplay::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::core::GUID;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) struct Fixture {
    size: (usize, usize),
    frame: u8,
}
impl Fixture {
    pub fn new(m: Mode) -> Self {
        Self {
            size: (m.width as usize, m.height as usize),
            frame: 0,
        }
    }
}
impl Source for Fixture {
    fn next(&mut self, ms: u32) -> windows::core::Result<Option<Frame>> {
        if self.frame >= 2 {
            std::thread::sleep(Duration::from_millis(ms as u64));
            return Ok(None);
        }
        let (w, h) = self.size;
        let mut pixels = vec![0; w * h * 4];
        if self.frame > 0 {
            for y in 40..90 {
                for x in 60..160 {
                    pixels[4 * (y * w + x) + 2] = 255
                }
            }
        }
        self.frame += 1;
        Ok(Frame::new(w, h, pixels))
    }
}
struct Owned {
    session: Session,
    allowed: Vec<Mode>,
    mode: Mode,
    health: Health,
    since: Instant,
}
pub struct Server {
    demo: bool,
    sessions: BTreeMap<String, Owned>,
}
impl Owned {
    fn describe(&self) -> Value {
        json!({"mode":self.mode,"screen":self.session.screen,"age_ms":self.since.elapsed().as_millis(),"revision":self.session.reader.token(),"seq":self.session.reader.sequence()})
    }
    fn status(&mut self, q: &Value) -> Result<Value> {
        let mut data = self.session.run(
            q,
            if q.get("since").is_some() {
                "check"
            } else {
                "info"
            },
            Duration::from_millis(400),
        )?;
        let reader = &self.session.reader;
        if let Some(f) = reader.latest() {
            data["cached_bytes"] = json!(f.bgra().len());
            data["health"] =
                json!(
                    self.health
                        .observe(f, reader.sequence(), reader.revision(), Instant::now())
                );
        }
        data["age_ms"] = json!(self.since.elapsed().as_millis());
        data["server_process"] = super::resources::stats();
        if q.get("since").is_some() {
            data["valid"] = json!(true)
        }
        Ok(data)
    }
}
impl Server {
    pub fn new(demo: bool) -> Self {
        Self {
            demo,
            sessions: BTreeMap::new(),
        }
    }
    fn call(&mut self, tool: &str, q: &Value, cancel: &AtomicBool) -> Result<Value> {
        let timeout = Duration::from_millis(q["timeout_ms"].as_u64().unwrap_or(
            if matches!(tool, "display_create" | "display_resize") {
                6000
            } else {
                3000
            },
        ));
        match tool {
            "display_list" => {
                let screens = if self.demo {
                    vec![]
                } else {
                    litedisplay::screens()?
                };
                let owned = self
                    .sessions
                    .iter()
                    .map(|(id, s)| {
                        let mut d = s.describe();
                        d["lease_id"] = json!(id);
                        d
                    })
                    .collect::<Vec<_>>();
                return Ok(json!({"displays":screens,"leases":owned}));
            }
            "display_diagnose" => {
                let mut v = json!({"version":env!("CARGO_PKG_VERSION"),"connection_limit":4,"owned":self.sessions.len(),"modes":MODES,"scope":"connection_leases_only"});
                if !self.demo {
                    v["interface_present"] = json!(Lease::present()?);
                    match Lease::capabilities() {
                        Ok(c) => v["driver"] = json!(c),
                        Err(e) => v["driver_error"] = json!(e.to_string()),
                    }
                }
                return Ok(v);
            }
            "display_create" => {
                if self.sessions.len() >= 4 {
                    return Err("CAPACITY".into());
                }
                let m = q["mode"]
                    .as_str()
                    .unwrap_or("1280x720@60")
                    .parse::<Mode>()?;
                let mut allowed = MODES.to_vec();
                if !allowed.contains(&m) {
                    allowed.push(m);
                }
                if let Some(extras) = q["extra_modes"].as_array() {
                    for item in extras {
                        let x = item.as_str().ok_or("INVALID_MODE")?.parse()?;
                        if !allowed.contains(&x) {
                            allowed.push(x)
                        }
                    }
                }
                if allowed.len() > MODES.len() + 8 {
                    return Err("TOO_MANY_MODES".into());
                }
                let id = format!("{:?}", GUID::new()?);
                let start = Instant::now();
                let mut args = q.clone();
                args["mode"] = json!(format!("{}x{}@{}", m.width, m.height, m.hz));
                let mut s = if self.demo {
                    Session::fixture(m)
                } else {
                    ipc::create("--virtual", &args, timeout)?
                };
                s.run(
                    &Value::Null,
                    "next",
                    timeout.saturating_sub(start.elapsed()),
                )?;
                if cancel.load(Ordering::Relaxed) {
                    return Err("CANCELLED".into());
                }
                let owned = Owned {
                    session: s,
                    mode: m,
                    allowed,
                    health: Health::default(),
                    since: start,
                };
                let mut v = owned.describe();
                v["lease_id"] = json!(id);
                self.sessions.insert(id, owned);
                return Ok(v);
            }
            _ => (),
        }
        let id = q["lease_id"].as_str().ok_or("MISSING_LEASE")?;
        if tool == "display_release" {
            let s = self.sessions.remove(id).ok_or("UNKNOWN_LEASE")?;
            s.session.close()?;
            return Ok(json!({"released":true,"lease_id":id}));
        }
        let owned = self.sessions.get_mut(id).ok_or("UNKNOWN_LEASE")?;
        let mut data = match tool {
            "display_status" => owned.status(q)?,
            "display_capture" => {
                let tiled = q["tiles"].as_bool().unwrap_or(false);
                if tiled && q["max_side"].as_u64().unwrap_or(0) > 0 {
                    return Err("TILES_REQUIRE_NATIVE_SIZE".into());
                }
                owned
                    .session
                    .run(q, if tiled { "tiles" } else { "observe" }, timeout)?
            }
            "display_wait" => wait(&mut owned.session, q, timeout, cancel)?,
            "display_resize" => {
                let mode = q["mode"].as_str().ok_or("MISSING_MODE")?.parse::<Mode>()?;
                if !owned.allowed.contains(&mode) {
                    return Err("MODE_NOT_ADVERTISED".into());
                }
                let start = Instant::now();
                if self.demo {
                    owned.session = Session::fixture(mode)
                } else {
                    owned.session.run(q, "resize", timeout)?;
                }
                owned.mode = mode;
                owned.health = Health::default();
                owned.session.run(
                    &Value::Null,
                    "next",
                    timeout.saturating_sub(start.elapsed()),
                )?;
                owned.describe()
            }
            _ => return Err("UNKNOWN_TOOL".into()),
        };
        data["lease_id"] = json!(id);
        data["mode"] = json!(owned.mode);
        Ok(data)
    }
    pub fn execute(&mut self, name: &str, q: &Value, cancel: &AtomicBool) -> Value {
        let result = self.call(name, q, cancel).and_then(|mut data| {
            data["simulated"] = json!(self.demo);
            let mut images = vec![];
            let mut total = 0;
            let mut move_png = |piece: &mut Value| {
                if let Some(png) = piece.as_object_mut().and_then(|x| x.remove("png")) {
                    total += png.as_str().map_or(0, str::len);
                    piece["image_index"] = json!(images.len());
                    images.push(json!({"type":"image","mimeType":"image/png","data":png}))
                }
            };
            move_png(&mut data);
            if let Some(parts) = data["parts"].as_array_mut() {
                for part in parts {
                    move_png(part)
                }
            }
            if total > 10 * 1024 * 1024 {
                return Err("IMAGE_TOO_LARGE: use rect or max_side".into());
            }
            let mut blocks = vec![json!({"type":"text","text":data.to_string()})];
            blocks.extend(images);
            Ok(json!({"isError":false,"content":blocks,"structuredContent":data}))
        });
        result.unwrap_or_else(|e| {
            let text=e.to_string();
            let code=match e.downcast_ref::<std::io::Error>().and_then(std::io::Error::raw_os_error){
                Some(170)=>"CAPACITY",Some(5)=>"ACCESS_DENIED",
                _ if text.contains("interface unavailable")=>"DRIVER_UNAVAILABLE",
                _ if text.contains("unsupported mode")||text.contains("unsupported resolution")=>"INVALID_MODE",
                _=>{
                    let tag=text.split([' ',':','(']).next().unwrap_or_default();
                    if !tag.is_empty() && tag.chars().all(|c|c.is_ascii_uppercase()||c=='_'){tag}else{"OPERATION_FAILED"}
                }
            };
            let info=json!({"error":code,"detail":text,"simulated":self.demo});
            json!({"isError":true,"content":[{"type":"text","text":info.to_string()}],"structuredContent":info})
        })
    }
}
fn wait(session: &mut Session, q: &Value, timeout: Duration, cancel: &AtomicBool) -> Result<Value> {
    session.validate()?;
    let start = Instant::now();
    let r = &mut session.reader;
    let f = r.latest().ok_or("NO_FRAME")?;
    let area = if q["rect"].is_null() {
        f.full()
    } else {
        serde_json::from_value(q["rect"].clone())?
    };
    let condition = q["condition"].as_str().ok_or("INVALID_CONDITION")?;
    let previous = if let Some(t) = q.get("since") {
        match r.since(&serde_json::from_value(t.clone())?, area) {
            Difference::Resync => return Err("STALE_OBSERVATION".into()),
            Difference::Same => false,
            Difference::Changed(_) => true,
        }
    } else {
        false
    };
    let mut cfg = Watch {
        quiet_ms: if condition == "change" {
            0
        } else {
            q["quiet_ms"].as_u64().unwrap_or(300)
        },
        require_change: condition != "stable" && !previous,
        ..Default::default()
    };
    if let Some(v) = q.get("ignore") {
        cfg.ignore = serde_json::from_value(v.clone())?
    }
    cfg.learn_animation = q["learn_animation"] == true;
    cfg.tolerance = q["tolerance"].as_u64().unwrap_or(0) as u8;
    cfg.max_changed_pixels = q["max_changed_pixels"].as_u64().unwrap_or(0) as usize;
    cfg.max_changed_bp = q["max_changed_bp"].as_u64().unwrap_or(0) as u32;
    let mut detector = Stability::new(f, area, cfg, start)?;
    let epoch = r.source().generation();
    let report = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("CANCELLED".into());
        }
        let elapsed = start.elapsed();
        let report = detector.report(Instant::now());
        if report.outcome == WatchOutcome::Quiet || elapsed >= timeout {
            break report;
        }
        let delta = r.poll((timeout - elapsed).as_millis().clamp(1, 80) as u32)?;
        if epoch != r.source().generation() {
            return Err("LAYOUT_CHANGED".into());
        }
        if delta.and_then(|d| d.intersect(area)).is_some() {
            detector.sample(r.latest().unwrap(), Instant::now())?;
        }
    };
    session.validate()?;
    if session.reader.latest().is_none() {
        return Err("LAYOUT_CHANGED".into());
    }
    let mut data = session.metadata(None);
    data["outcome"] = json!(if report.outcome != WatchOutcome::Quiet {
        "timeout"
    } else if condition == "change" {
        "changed"
    } else {
        "stable"
    });
    data["changed"] = json!(previous || report.changed);
    data["watch"] = json!(report);
    Ok(data)
}
