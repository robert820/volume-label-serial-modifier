//! Update *notification* only: asks the GitHub Releases API whether a newer stable release exists.
//! It never downloads or runs anything; the UI opens the official release page in the browser.
//!
//! Design: no TLS/HTTP crates; on Windows the request goes through
//! the OS WinHTTP, loaded with LoadLibrary at run time, so a missing winhttp.dll only makes the check fail
//! and never stops the program from loading. Everything else here is pure and unit-tested with canned replies.

use std::collections::HashMap;

/// Official GitHub repository (owner/name) whose Releases are checked.
/// Empty string = "not configured": the UI then says so and never touches the network.
pub const UPDATE_REPO: &str = "robert820/volume-label-serial-modifier";
/// Minimum time between automatic background checks.
pub const AUTO_INTERVAL_SECS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResp {
    pub status: u32,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// The repository has no published (non-draft) release yet; this must not be reported as "up to date".
    NoRelease,
    Available { version: String, url: String, notes: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    NotConfigured,
    /// Could not reach GitHub (offline, DNS, TLS, timeout …).
    Network(String),
    RateLimited,
    Http(u32),
    BadResponse,
}

// ---------------------------------------------------------------- version comparison
/// Parses "v1.2.3" / "1.2" into numeric parts. Returns None for pre-release tags ("1.2.3-beta") or junk.
pub fn parse_version(s: &str) -> Option<Vec<u64>> {
    let s = s.trim().trim_start_matches(|c| c == 'v' || c == 'V');
    if s.is_empty() || s.contains('-') {
        return None;
    }
    let s = s.split('+').next()?;
    let mut parts = Vec::new();
    for p in s.split('.') {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

/// True when `latest` is numerically greater than `current` (missing parts count as 0).
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

// ---------------------------------------------------------------- tiny JSON reader (objects only at top level)
#[derive(Clone, Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num,
    Str(String),
    Arr,
    Obj,
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        self.ws();
        (self.b.get(self.i) == Some(&c)).then(|| self.i += 1)
    }
    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' | b'f' => out.push(b' '),
                        b'u' => {
                            let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            let mut cp = u32::from_str_radix(hex, 16).ok()?;
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&cp) && self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                                let lo = u32::from_str_radix(std::str::from_utf8(self.b.get(self.i + 2..self.i + 6)?).ok()?, 16).ok()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    self.i += 6;
                                }
                            }
                            let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => out.push(other), // " \ /
                    }
                }
                _ => out.push(c),
            }
        }
    }
    /// Parses and discards any value, returning its kind (strings keep their text).
    fn value(&mut self, keep: &mut Option<&mut HashMap<String, J>>) -> Option<J> {
        self.ws();
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        let r = match *self.b.get(self.i)? {
            b'"' => J::Str(self.string()?),
            b'{' => {
                self.i += 1;
                let mut first = true;
                loop {
                    self.ws();
                    if self.b.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        break;
                    }
                    if !first {
                        self.eat(b',')?;
                    }
                    first = false;
                    let k = self.string()?;
                    self.eat(b':')?;
                    let v = self.value(&mut None)?;
                    if let Some(m) = keep {
                        m.entry(k).or_insert(v);
                    }
                }
                J::Obj
            }
            b'[' => {
                self.i += 1;
                let mut first = true;
                loop {
                    self.ws();
                    if self.b.get(self.i) == Some(&b']') {
                        self.i += 1;
                        break;
                    }
                    if !first {
                        self.eat(b',')?;
                    }
                    first = false;
                    self.value(&mut None)?;
                }
                J::Arr
            }
            b't' if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                J::Bool(true)
            }
            b'f' if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                J::Bool(false)
            }
            b'n' if self.b[self.i..].starts_with(b"null") => {
                self.i += 4;
                J::Null
            }
            b'-' | b'0'..=b'9' => {
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                J::Num
            }
            _ => return None,
        };
        self.depth -= 1;
        Some(r)
    }
}

/// Top-level fields of a JSON object (nested values are validated but only their kind is kept).
fn top_level(body: &[u8]) -> Option<HashMap<String, J>> {
    let mut m = HashMap::new();
    let mut p = P { b: body, i: 0, depth: 0 };
    p.ws();
    if p.b.get(p.i) != Some(&b'{') {
        return None;
    }
    // re-use value() but keep the first level
    p.i += 1;
    let mut first = true;
    loop {
        p.ws();
        if p.b.get(p.i) == Some(&b'}') {
            break;
        }
        if !first {
            p.eat(b',')?;
        }
        first = false;
        let k = p.string()?;
        p.eat(b':')?;
        let v = p.value(&mut None)?;
        m.entry(k).or_insert(v);
    }
    Some(m)
}

// ---------------------------------------------------------------- release check
fn valid_repo(repo: &str) -> bool {
    let mut it = repo.split('/');
    let (Some(o), Some(n), None) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    let ok = |s: &str| !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    ok(o) && ok(n)
}

/// Only the project's own GitHub release pages may be opened from the UI.
pub fn is_official_url(repo: &str, url: &str) -> bool {
    valid_repo(repo) && url.starts_with(&format!("https://github.com/{repo}/releases")) && !url.contains(['\\', ' ', '\n', '"', '@'])
}

/// Short plain-text excerpt of release notes: first non-empty lines, markdown marks stripped, capped.
fn excerpt(body: &str) -> String {
    let lines: Vec<String> = body
        .lines()
        .map(|l| l.trim().trim_start_matches(|c| c == '#' || c == '*' || c == '-' || c == ' ').trim().to_string())
        .filter(|l| !l.is_empty())
        .take(4)
        .collect();
    let s = lines.join("\n");
    if s.chars().count() > 240 {
        let cut: String = s.chars().take(240).collect();
        format!("{cut}…")
    } else {
        s
    }
}

/// Pure decision logic over one HTTP reply of `GET /repos/{repo}/releases/latest`.
pub fn evaluate(repo: &str, current: &str, resp: &HttpResp) -> Result<Outcome, UpdateError> {
    match resp.status {
        200 => {}
        404 => return Ok(Outcome::NoRelease),
        403 | 429 => return Err(UpdateError::RateLimited),
        s => return Err(UpdateError::Http(s)),
    }
    let f = top_level(&resp.body).ok_or(UpdateError::BadResponse)?;
    let s = |k: &str| match f.get(k) {
        Some(J::Str(v)) => Some(v.clone()),
        _ => None,
    };
    let flag = |k: &str| matches!(f.get(k), Some(J::Bool(true)));
    let tag = s("tag_name").ok_or(UpdateError::BadResponse)?;
    if flag("draft") || flag("prerelease") {
        return Ok(Outcome::NoRelease);
    }
    // A tag that is not a plain version (e.g. "1.2.0-beta") is a preview: ignore it.
    let Some(_) = parse_version(&tag) else {
        return Ok(Outcome::NoRelease);
    };
    if !is_newer(&tag, current) {
        return Ok(Outcome::UpToDate);
    }
    let page = s("html_url").filter(|u| is_official_url(repo, u)).unwrap_or_else(|| format!("https://github.com/{repo}/releases/tag/{tag}"));
    if !is_official_url(repo, &page) {
        return Err(UpdateError::BadResponse);
    }
    Ok(Outcome::Available {
        version: tag.trim_start_matches(|c| c == 'v' || c == 'V').to_string(),
        url: page,
        notes: excerpt(&s("body").unwrap_or_default()),
    })
}

/// Full check through an injected transport (the real one is [`http_get`]).
pub fn check_with(repo: &str, current: &str, fetch: &dyn Fn(&str) -> Result<HttpResp, String>) -> Result<Outcome, UpdateError> {
    if repo.trim().is_empty() {
        return Err(UpdateError::NotConfigured);
    }
    if !valid_repo(repo) {
        return Err(UpdateError::NotConfigured);
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = fetch(&url).map_err(UpdateError::Network)?;
    evaluate(repo, current, &resp)
}

// ---------------------------------------------------------------- persisted preferences
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub auto_check: bool,
    /// Unix seconds of the last completed check (0 = never).
    pub last_check: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { auto_check: true, last_check: 0 }
    }
}

impl Prefs {
    pub fn parse(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "auto_check" => p.auto_check = v.trim() != "0",
                    "last_check" => p.last_check = v.trim().parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        p
    }
    pub fn serialize(&self) -> String {
        format!("auto_check={}\nlast_check={}\n", u8::from(self.auto_check), self.last_check)
    }
    /// Whether the background check should run now.
    pub fn due(&self, now: u64) -> bool {
        self.auto_check && (self.last_check == 0 || now.saturating_sub(self.last_check) >= AUTO_INTERVAL_SECS || self.last_check > now)
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn prefs_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
    Some(std::path::PathBuf::from(base).join("volume_label_serial_modifier").join("settings.ini"))
}

pub fn load_prefs() -> Prefs {
    prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Prefs::parse(&t)).unwrap_or_default()
}

/// Best effort: failing to save must never disturb the program.
pub fn save_prefs(p: &Prefs) {
    if let Some(path) = prefs_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, p.serialize());
    }
}

// ---------------------------------------------------------------- transport: WinHTTP loaded at run time
#[cfg(windows)]
pub fn http_get(url: &str) -> Result<HttpResp, String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }
    type FnOpen = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> *mut c_void;
    type FnConnect = unsafe extern "system" fn(*mut c_void, *const u16, u16, u32) -> *mut c_void;
    type FnOpenRequest = unsafe extern "system" fn(*mut c_void, *const u16, *const u16, *const u16, *const u16, *const *const u16, u32) -> *mut c_void;
    type FnSetOption = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> i32;
    type FnSetTimeouts = unsafe extern "system" fn(*mut c_void, i32, i32, i32, i32) -> i32;
    type FnSend = unsafe extern "system" fn(*mut c_void, *const u16, u32, *mut c_void, u32, u32, usize) -> i32;
    type FnRecv = unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32;
    type FnQuery = unsafe extern "system" fn(*mut c_void, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
    type FnRead = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> i32;
    type FnClose = unsafe extern "system" fn(*mut c_void) -> i32;

    let rest = url.strip_prefix("https://").ok_or("only https is supported")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host != "api.github.com" {
        return Err("host not allowed".into());
    }
    const MAX: usize = 1024 * 1024;
    unsafe {
        let module = LoadLibraryW(wide("winhttp.dll").as_ptr());
        if module.is_null() {
            return Err("winhttp.dll not available".into());
        }
        macro_rules! sym {
            ($n:expr) => {{
                let p = GetProcAddress(module, concat!($n, "\0").as_ptr());
                if p.is_null() {
                    FreeLibrary(module);
                    return Err(format!("missing export {}", $n));
                }
                std::mem::transmute(p)
            }};
        }
        let open: FnOpen = sym!("WinHttpOpen");
        let connect: FnConnect = sym!("WinHttpConnect");
        let open_request: FnOpenRequest = sym!("WinHttpOpenRequest");
        let set_option: FnSetOption = sym!("WinHttpSetOption");
        let set_timeouts: FnSetTimeouts = sym!("WinHttpSetTimeouts");
        let send: FnSend = sym!("WinHttpSendRequest");
        let recv: FnRecv = sym!("WinHttpReceiveResponse");
        let query: FnQuery = sym!("WinHttpQueryHeaders");
        let read: FnRead = sym!("WinHttpReadData");
        let close: FnClose = sym!("WinHttpCloseHandle");

        let agent = wide(&format!("volume_label_serial_modifier/{}", env!("CARGO_PKG_VERSION")));
        let session = open(agent.as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0);
        if session.is_null() {
            FreeLibrary(module);
            return Err("WinHttpOpen failed".into());
        }
        let mut protocols: u32 = 0x0A80; // TLS 1.0-1.2 (needed on Windows 7)
        set_option(session, 84, &mut protocols as *mut u32 as *mut c_void, 4);
        set_timeouts(session, 8_000, 8_000, 10_000, 15_000);
        let host_w = wide(host);
        let conn = connect(session, host_w.as_ptr(), 443, 0);
        let result = if conn.is_null() {
            Err("WinHttpConnect failed".to_string())
        } else {
            let (verb, path_w) = (wide("GET"), wide(path));
            let req = open_request(conn, verb.as_ptr(), path_w.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0x0080_0000);
            let r = if req.is_null() {
                Err("WinHttpOpenRequest failed".to_string())
            } else {
                let r = (|| -> Result<HttpResp, String> {
                    let headers = wide("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
                    if send(req, headers.as_ptr(), u32::MAX, std::ptr::null_mut(), 0, 0, 0) == 0 {
                        return Err("WinHttpSendRequest failed".into());
                    }
                    if recv(req, std::ptr::null_mut()) == 0 {
                        return Err("WinHttpReceiveResponse failed".into());
                    }
                    let mut status: u32 = 0;
                    let mut size: u32 = 4;
                    query(req, 19 | 0x2000_0000, std::ptr::null(), &mut status as *mut u32 as *mut c_void, &mut size, std::ptr::null_mut());
                    let mut body = Vec::new();
                    let mut buf = vec![0u8; 16 * 1024];
                    loop {
                        let mut n: u32 = 0;
                        if read(req, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n) == 0 {
                            return Err("WinHttpReadData failed".into());
                        }
                        if n == 0 {
                            break;
                        }
                        body.extend_from_slice(&buf[..n as usize]);
                        if body.len() > MAX {
                            return Err("response too large".into());
                        }
                    }
                    Ok(HttpResp { status, body })
                })();
                close(req);
                r
            };
            close(conn);
            r
        };
        close(session);
        FreeLibrary(module);
        result
    }
}

#[cfg(not(windows))]
pub fn http_get(_url: &str) -> Result<HttpResp, String> {
    Err("not supported on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPO: &str = "robert820/volume-label-serial-modifier";

    fn ok(body: &str) -> HttpResp {
        HttpResp { status: 200, body: body.as_bytes().to_vec() }
    }
    fn release(tag: &str, extra: &str) -> String {
        format!(
            r##"{{"url":"https://api.github.com/x","html_url":"https://github.com/{REPO}/releases/tag/{tag}","author":{{"html_url":"https://github.com/robert820"}},"tag_name":"{tag}","draft":false,"prerelease":false,"body":"What's new\n- faster\n- fix","assets":[{{"name":"a.exe","draft":true}}]{extra}}}"##
        )
    }

    #[test]
    fn version_compare_is_numeric() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1"));
        assert!(!is_newer("0.2.0-beta", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn new_version_is_reported_with_official_url() {
        let o = evaluate(REPO, "0.1.0", &ok(&release("v0.2.0", ""))).unwrap();
        match o {
            Outcome::Available { version, url, notes } => {
                assert_eq!(version, "0.2.0");
                assert_eq!(url, format!("https://github.com/{REPO}/releases/tag/v0.2.0"));
                assert!(notes.contains("What's new") && notes.contains("faster"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn same_or_older_is_up_to_date() {
        assert_eq!(evaluate(REPO, "0.2.0", &ok(&release("v0.2.0", ""))).unwrap(), Outcome::UpToDate);
        assert_eq!(evaluate(REPO, "0.3.0", &ok(&release("v0.2.0", ""))).unwrap(), Outcome::UpToDate);
    }

    #[test]
    fn no_release_is_not_up_to_date() {
        assert_eq!(evaluate(REPO, "0.1.0", &HttpResp { status: 404, body: b"{\"message\":\"Not Found\"}".to_vec() }).unwrap(), Outcome::NoRelease);
    }

    #[test]
    fn drafts_and_prereleases_are_ignored() {
        let draft = release("v9.0.0", "").replace("\"draft\":false", "\"draft\":true");
        assert_eq!(evaluate(REPO, "0.1.0", &ok(&draft)).unwrap(), Outcome::NoRelease);
        let pre = release("v9.0.0", "").replace("\"prerelease\":false", "\"prerelease\":true");
        assert_eq!(evaluate(REPO, "0.1.0", &ok(&pre)).unwrap(), Outcome::NoRelease);
        assert_eq!(evaluate(REPO, "0.1.0", &ok(&release("v9.0.0-beta1", ""))).unwrap(), Outcome::NoRelease);
    }

    #[test]
    fn rate_limit_http_error_and_garbage() {
        assert_eq!(evaluate(REPO, "0.1.0", &HttpResp { status: 403, body: vec![] }), Err(UpdateError::RateLimited));
        assert_eq!(evaluate(REPO, "0.1.0", &HttpResp { status: 429, body: vec![] }), Err(UpdateError::RateLimited));
        assert_eq!(evaluate(REPO, "0.1.0", &HttpResp { status: 500, body: vec![] }), Err(UpdateError::Http(500)));
        assert_eq!(evaluate(REPO, "0.1.0", &ok("<html>proxy</html>")), Err(UpdateError::BadResponse));
        assert_eq!(evaluate(REPO, "0.1.0", &ok("{\"tag_name\":")), Err(UpdateError::BadResponse));
        assert_eq!(evaluate(REPO, "0.1.0", &ok("{\"name\":\"x\"}")), Err(UpdateError::BadResponse));
    }

    #[test]
    fn foreign_release_page_is_replaced_by_official_one() {
        let evil = release("v0.2.0", "").replace(&format!("https://github.com/{REPO}/releases/tag/v0.2.0"), "https://evil.example/download.exe");
        match evaluate(REPO, "0.1.0", &ok(&evil)).unwrap() {
            Outcome::Available { url, .. } => assert!(is_official_url(REPO, &url)),
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn transport_errors_and_missing_config() {
        let offline = |_: &str| -> Result<HttpResp, String> { Err("WinHttpSendRequest failed".into()) };
        assert!(matches!(check_with(REPO, "0.1.0", &offline), Err(UpdateError::Network(_))));
        assert_eq!(check_with("", "0.1.0", &offline), Err(UpdateError::NotConfigured));
        assert_eq!(check_with("not a repo", "0.1.0", &offline), Err(UpdateError::NotConfigured));
        let seen = std::cell::RefCell::new(String::new());
        let spy = |u: &str| -> Result<HttpResp, String> {
            *seen.borrow_mut() = u.to_string();
            Ok(ok(&release("v0.1.0", "")))
        };
        assert_eq!(check_with(REPO, "0.1.0", &spy), Ok(Outcome::UpToDate));
        assert_eq!(*seen.borrow(), format!("https://api.github.com/repos/{REPO}/releases/latest"));
    }

    #[test]
    fn prefs_roundtrip_and_schedule() {
        let p = Prefs { auto_check: false, last_check: 123 };
        assert_eq!(Prefs::parse(&p.serialize()), p);
        assert_eq!(Prefs::parse(""), Prefs::default());
        assert_eq!(Prefs::parse("auto_check=0\nlast_check=bogus"), Prefs { auto_check: false, last_check: 0 });
        let now = 1_000_000;
        assert!(Prefs { auto_check: true, last_check: 0 }.due(now));
        assert!(!Prefs { auto_check: true, last_check: now - 3600 }.due(now));
        assert!(Prefs { auto_check: true, last_check: now - AUTO_INTERVAL_SECS }.due(now));
        assert!(!Prefs { auto_check: false, last_check: 0 }.due(now));
        assert!(Prefs { auto_check: true, last_check: now + 99 }.due(now)); // clock went backwards
    }

    #[test]
    fn only_official_pages_may_be_opened() {
        assert!(is_official_url(REPO, &format!("https://github.com/{REPO}/releases/tag/v1")));
        assert!(!is_official_url(REPO, "https://github.com/other/repo/releases"));
        assert!(!is_official_url(REPO, &format!("http://github.com/{REPO}/releases")));
        assert!(!is_official_url(REPO, &format!("https://github.com/{REPO}/releases\\..")));
    }
}
