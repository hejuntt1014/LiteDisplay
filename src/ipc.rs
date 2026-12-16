use base64::{Engine, engine::general_purpose::STANDARD};
use litedisplay::*;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) enum Stream {
    Fixture(crate::mcp::Fixture),
    Test(Demo),
    Driver(Virtual),
    Region(RegionReader),
    Output(Desktop),
}
impl Source for Stream {
    fn invalidate(&mut self) {
        match self {
            Self::Driver(v) => v.invalidate(),
            Self::Region(v) => v.invalidate(),
            _ => (),
        }
    }
    fn generation(&self) -> Option<u64> {
        match self {
            Self::Driver(v) => v.epoch,
            Self::Region(v) => v.generation(),
            _ => None,
        }
    }
    fn update(&mut self, ms: u32, has_base: bool) -> windows::core::Result<Option<Update>> {
        match self {
            Self::Driver(d) => d.update(ms, has_base),
            _ => Ok(self.next(ms)?.map(Update::Full)),
        }
    }
    fn next(&mut self, ms: u32) -> windows::core::Result<Option<Frame>> {
        match self {
            Self::Test(d) => d.next(ms),
            Self::Fixture(d) => d.next(ms),
            Self::Driver(d) => d.next(ms),
            Self::Output(d) => d.next(ms),
            Self::Region(d) => d.next(ms),
        }
    }
}
pub(crate) struct Session {
    pub(crate) reader: Reader<Stream>,
    pub(crate) screen: Option<Screen>,
    slot: Option<u32>,
    encoded: Option<(Revision, View, String)>,
}
pub(crate) fn create(scope: &str, q: &Value, limit: Duration) -> Result<Session> {
    let mut slot = None;
    let (source, screen) = match scope {
        "--demo" => (Stream::Test(Demo::default()), None),
        "--virtual" => {
            let mode = match &q["mode"] {
                Value::Null => Mode::default(),
                Value::String(s) => s.parse()?,
                v => Mode::at(v.as_u64().ok_or("INVALID_MODE")?)?,
            };
            let mut extras = vec![];
            if let Some(list) = q.get("extra_modes") {
                for m in list.as_array().ok_or("INVALID_MODE")? {
                    extras.push(m.as_str().ok_or("INVALID_MODE")?.parse::<Mode>()?)
                }
            }
            let (lease, s) = Lease::with_modes(mode, &extras, limit)?;
            slot = Some(lease.target()?.2);
            if let Some(region) = q.get("region") {
                if q["cpu"] == true || q.get("transport").is_some() {
                    return Err("INCOMPATIBLE_REGION".into());
                }
                (
                    Stream::Region(lease.region(serde_json::from_value(region.clone())?)?),
                    Some(s),
                )
            } else {
                let mut v = lease.source();
                let path = if q["cpu"] == true {
                    Transport::Staging
                } else if let Some(profile) = q.get("profile") {
                    serde_json::from_value::<Profile>(profile.clone())?.choose(&s)
                } else if let Some(t) = q.get("transport") {
                    serde_json::from_value(t.clone())?
                } else {
                    Transport::Auto
                };
                v.select(path)?;
                (Stream::Driver(v), Some(s))
            }
        }
        id => {
            let s = screens()?
                .into_iter()
                .find(|s| s.id.eq_ignore_ascii_case(id) && !s.mirrored)
                .ok_or("NOT_FOUND")?;
            let display = displays()?
                .into_iter()
                .find(|d| d.id.eq_ignore_ascii_case(id))
                .ok_or("NO_DXGI")?;
            (Stream::Output(display.open()?), Some(s))
        }
    };
    Ok(Session {
        reader: Reader::new(source),
        screen,
        slot,
        encoded: None,
    })
}
fn parameter(q: &Value, name: &str, default: u64) -> Result<u64> {
    match &q[name] {
        Value::Null => Ok(default),
        v => Ok(v.as_u64().ok_or("INVALID_NUMBER")?),
    }
}
impl Session {
    pub(crate) fn fixture(mode: Mode) -> Self {
        Self {
            reader: Reader::new(Stream::Fixture(crate::mcp::Fixture::new(mode))),
            screen: None,
            slot: None,
            encoded: None,
        }
    }
    pub(crate) fn close(self) -> Result<()> {
        match self.reader.into_source() {
            Stream::Driver(v) => v.lease.detach()?,
            Stream::Region(v) => v.into_lease().detach()?,
            _ => (),
        }
        Ok(())
    }
    pub(crate) fn validate(&mut self) -> Result<()> {
        if let Some(s) = &mut self.screen {
            let now = screens()?
                .into_iter()
                .find(|x| x.adapter == s.adapter && x.target == s.target)
                .ok_or("MODE_CHANGED")?;
            let mut now = now;
            if (s.size() != now.size() || (s.hz - now.hz).abs() >= 1.0)
                && s.id == now.id
                && !now.primary
                && !now.mirrored
            {
                let owner = match self.reader.source() {
                    Stream::Driver(d) => Some(&d.lease),
                    Stream::Region(d) => Some(&d.stream().lease),
                    _ => None,
                };
                if let Some(lease) = owner {
                    let fixed = lease.reconcile(s, Duration::from_millis(1300));
                    self.reader.invalidate();
                    self.encoded = None;
                    now = fixed?.0;
                }
            }
            let dims = match self.reader.source() {
                Stream::Region(v) => (v.region().width, v.region().height),
                _ => now.size(),
            };
            if !s.same_surface(&now) || self.reader.latest().is_some_and(|f| f.size() != dims) {
                return Err("MODE_CHANGED".into());
            }
            if s.x != now.x || s.y != now.y {
                if !matches!(self.reader.source(), Stream::Driver(_) | Stream::Region(_)) {
                    return Err("MODE_CHANGED".into());
                }
                self.reader.invalidate();
                self.encoded = None;
            }
            *s = now;
        }
        Ok(())
    }
    pub(crate) fn metadata(&self, dirty: Option<Rect>) -> Value {
        let r = &self.reader;
        let mut value = json!({"screen":self.screen,"seq":r.sequence(),"us":r.timestamp_us(),"dirty":dirty,"revision":r.token()});
        match r.source() {
            Stream::Driver(v) => {
                value["backend"] = json!(v.backend);
                value["driver_seq"] = json!(v.sequence);
                value["qpc"] = json!(v.qpc);
                value["render_adapter"] = json!(v.adapter());
                value["gpu_error"] = json!(v.gpu_error);
                value["slot"] = json!(self.slot);
                value["event_driven"] = json!(v.event_driven());
                value["missed"] = json!(v.missed);
                value["patches"] = json!(v.partial);
                value["activation_attempts"] = json!(v.lease.activation_attempts());
                value["atlases"] = json!(v.atlases);
                value["transport"] = json!(v.transport());
                value["bgra_bytes"] = json!(v.transferred);
            }
            Stream::Region(d) => {
                let v = d.stream();
                value["backend"] = json!("region");
                value["region"] = json!(d.region());
                value["skipped"] = json!(d.skipped());
                value["bgra_bytes"] = json!(v.transferred);
                value["slot"] = json!(self.slot);
                value["driver_seq"] = json!(v.sequence);
            }
            Stream::Test(_) | Stream::Fixture(_) => value["backend"] = json!("demo"),
            Stream::Output(_) => value["backend"] = json!("dxgi"),
        }
        value
    }
    fn sample(&mut self, after: Option<u64>, limit: Duration) -> Result<Option<Rect>> {
        let r = &mut self.reader;
        if after.is_some_and(|a| a > r.sequence()) {
            return Err("BAD_SEQUENCE".into());
        }
        let start = Instant::now();
        loop {
            let wait = if r.latest().is_none() || after == Some(r.sequence()) {
                limit.saturating_sub(start.elapsed()).as_millis().min(250) as u32
            } else {
                0
            };
            match r.poll(wait) {
                Ok(d) if r.latest().is_some() && after != Some(r.sequence()) => return Ok(d),
                Ok(_) => (),
                Err(e) if e.code().0 as u32 == 0x80070015 => std::thread::sleep(
                    Duration::from_millis(12).min(limit.saturating_sub(start.elapsed())),
                ),
                Err(e) => return Err(e.into()),
            }
            if start.elapsed() >= limit {
                return Err("TIMEOUT".into());
            }
        }
    }
    fn image(&mut self, view: View, result: &mut Value) -> Result<()> {
        let rev = self.reader.token().ok_or("NO_FRAME")?;
        let cache_hit = self
            .encoded
            .as_ref()
            .is_some_and(|(key, layout, _)| *key == rev && *layout == view);
        if !cache_hit {
            let bytes = self.reader.latest().ok_or("NO_FRAME")?.encode_png(view)?;
            self.encoded = Some((rev, view, STANDARD.encode(bytes)));
        }
        result["png"] = Value::String(self.encoded.as_ref().unwrap().2.clone());
        result["cached"] = json!(cache_hit);
        result["rect"] = json!(view.region);
        result["width"] = json!(view.width);
        result["height"] = json!(view.height);
        Ok(())
    }
    pub(crate) fn run(&mut self, q: &Value, op: &str, limit: Duration) -> Result<Value> {
        self.validate()?;
        if op == "resize" {
            if !matches!(self.reader.source(), Stream::Driver(_)) {
                return Err("UNSUPPORTED".into());
            }
            let mode = match &q["mode"] {
                Value::String(s) => s.parse()?,
                v => Mode::at(v.as_u64().ok_or("INVALID_MODE")?)?,
            };
            self.encoded = None;
            self.screen = Some(self.reader.reconfigure(|stream| -> Result<Screen> {
                let Stream::Driver(v) = stream else {
                    return Err("UNSUPPORTED".into());
                };
                let path = v.transport();
                if path == Transport::Dxgi {
                    v.select(Transport::Auto)?
                }
                let screen = v.lease.resize(mode, limit)?;
                if path == Transport::Dxgi && v.select(path).is_err() {
                    v.select(Transport::Auto)?;
                }
                Ok(screen)
            })?);
            return Ok(self.metadata(None));
        }
        if op == "info" {
            return Ok(self.metadata(None));
        }
        if !matches!(
            op,
            "next" | "change" | "stable" | "png" | "observe" | "check" | "tiles" | "watch"
        ) {
            return Err("UNKNOWN_OP".into());
        }
        let after = q
            .get("after")
            .map(|a| a.as_u64().ok_or("BAD_SEQUENCE"))
            .transpose()?;
        let base: Option<Revision> = serde_json::from_value(q["since"].clone())?;
        let initial = Instant::now();
        let mut dirty = if op != "change" || self.reader.latest().is_none() || base.is_some() {
            self.sample(after, limit)?
        } else {
            None
        };
        let r = &mut self.reader;
        let frame = r.latest().ok_or("NO_FRAME")?;
        let area: Rect = if q["rect"].is_null() {
            frame.full()
        } else {
            serde_json::from_value(q["rect"].clone())?
        };
        if !area.valid(frame.size()) {
            return Err("INVALID_REGION".into());
        }
        let left = limit.saturating_sub(initial.elapsed());
        let mut report = None;
        match op {
            "watch" => {
                let policy = if q["watch"].is_null() {
                    Watch::default()
                } else {
                    serde_json::from_value(q["watch"].clone())?
                };
                report = Some(r.watch(area, policy, left)?);
                dirty = None
            }
            "stable" => {
                let quiet = Duration::from_millis(parameter(q, "quiet_ms", 300)?);
                if !r.wait_quiet(area, quiet, left)? {
                    return Err("TIMEOUT".into());
                }
                dirty = None;
            }
            "change" => {
                dirty = match base.as_ref().map(|key| r.since(key, area)) {
                    Some(Difference::Resync) => return Err("STALE_OBSERVATION".into()),
                    Some(Difference::Changed(d)) => Some(d),
                    _ => r.wait_change(area, left)?,
                };
                if dirty.is_none() {
                    return Err("TIMEOUT".into());
                }
            }
            "check" => {
                if r.since(base.as_ref().ok_or("MISSING_REVISION")?, area) != Difference::Same {
                    return Err("STALE_OBSERVATION".into());
                }
            }
            _ => (),
        }
        self.validate()?;
        if self.reader.latest().is_none() {
            return Err("LAYOUT_CHANGED".into());
        }
        let mut value = self.metadata(dirty);
        if let Some(w) = report {
            value["watch"] = json!(w)
        }
        if op == "tiles" {
            let plan = self.reader.tiles(
                area,
                base.as_ref(),
                parameter(q, "padding", 0)? as usize,
                parameter(q, "max_parts", 32)? as usize,
            )?;
            let f = self.reader.latest().ok_or("NO_FRAME")?;
            let mut parts = Vec::with_capacity(plan.parts.len());
            for view in plan.parts {
                parts.push(json!({"rect":view.region,"png":STANDARD.encode(f.encode_png(view)?)}))
            }
            value["parts"] = Value::Array(parts);
            value["delivery"] = json!(plan.delivery);
            value["area"] = json!(plan.area);
        }
        if op == "observe" {
            let plan = self.reader.observe(
                area,
                base.as_ref(),
                parameter(q, "padding", 20)? as usize,
                parameter(q, "max_side", 0)? as usize,
            )?;
            value["delivery"] = json!(plan.delivery);
            value["area"] = json!(area);
            if let Some(view) = plan.view {
                self.image(view, &mut value)?
            }
        } else if op == "png" {
            let width = parameter(q, "width", area.width as u64)? as usize;
            let v = View::fit(area, width, area.height).ok_or("INVALID_SIZE")?;
            self.image(v, &mut value)?;
        }
        Ok(value)
    }
}

fn request(session: &mut Option<Session>, scope: &str, q: Value) -> Result<Value> {
    if q["v"] != 1 {
        return Err("VERSION".into());
    }
    let limit = Duration::from_millis(parameter(&q, "timeout_ms", 3000)?.min(30000));
    match q["op"].as_str().ok_or("INVALID_REQUEST")? {
        "caps" => Ok(
            json!({"scope":scope,"driver":if scope=="--virtual"{Lease::capabilities().ok()}else{None},"modes":MODES,"revision_history":64,"ops":["open","resize","tiles","watch","info","next","change","stable","png","observe","check","close"],"max_timeout_ms":30000}),
        ),
        "open" => {
            if session.is_some() {
                return Err("BUSY".into());
            }
            let mut s = create(scope, &q, limit)?;
            let response = s.run(&q, "info", limit)?;
            *session = Some(s);
            Ok(response)
        }
        "close" => {
            if let Some(s) = session.take() {
                s.close()?
            }
            Ok(json!(true))
        }
        op => {
            let s = session.as_mut().ok_or("CLOSED")?;
            let result = s.run(&q, op, limit);
            if result
                .as_ref()
                .is_err_and(|e| e.to_string() == "MODE_CHANGED")
            {
                *session = None
            }
            result
        }
    }
}
pub fn serve(scope: &str) -> Result<()> {
    if scope.is_empty() {
        return Err("expected --virtual, --demo or exact display ID".into());
    }
    let mut session = None;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = String::new();
        let n = (&mut input).take(16385).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 16384 {
            return Err("oversize request".into());
        }
        let response = match serde_json::from_str(&line)
            .map_err(Into::into)
            .and_then(|q| request(&mut session, scope, q))
        {
            Ok(v) => json!({"v":1,"ok":true,"data":v}),
            Err(e) => json!({"v":1,"ok":false,"error":e.to_string()}),
        };
        writeln!(output, "{response}")?;
        output.flush()?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle() {
        let mut s = None;
        let mut call = |q| request(&mut s, "--demo", q);
        assert!(call(json!({"v":2,"op":"open"})).is_err());
        call(json!({"v":1,"op":"open"})).unwrap();
        assert!(call(json!({"v":1,"op":"open"})).is_err());
        assert_eq!(call(json!({"v":1,"op":"next"})).unwrap()["seq"], 1);
        let d=call(json!({"v":1,"op":"change","rect":{"x":70,"y":45,"width":2,"height":2},"timeout_ms":200})).unwrap();
        assert_eq!(d["dirty"]["width"], 100);
        assert!(call(json!({"v":1,"op":"change","timeout_ms":25})).is_err());
        call(json!({"v":1,"op":"close"})).unwrap();
        assert!(call(json!({"v":1,"op":"next"})).is_err());
    }
}
