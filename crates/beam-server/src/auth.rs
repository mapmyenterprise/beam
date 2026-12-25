//! Who is calling (backlog 71 step 1, 19.7; collaboration concept §6, §8 #4).
//!
//! - [`Authenticator`] is the one interface the sync and REST code use: it turns a request's
//!   headers into a user id. Today [`Sessions`] implements it with a session cookie; OIDC
//!   (story 71 step 2) creates sessions the same way after its own sign-in. Personal access tokens
//!   ([`new_access_token`], [`bearer`]) are kept apart: only `/api/v1` takes them, and it takes nothing else.
//! - Local accounts: argon2id password hashes at OWASP's minimum or above ([`Passwords`]),
//!   login failures limited per account and per client address ([`LoginLimiter`]), generic errors.
//! - Sessions: a random 256-bit token in the cookie `__Host-beam` (`Secure; HttpOnly;
//!   SameSite=Lax; Path=/`), a new one at every login, 30 minutes idle and 12 hours absolute by
//!   default, removed on the server at logout. Sessions live in memory: a restart signs everyone out.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::http::header::{AUTHORIZATION, COOKIE, ORIGIN};
use axum::http::{HeaderMap, HeaderValue};
use blake2::{Blake2s256, Digest};
use tokio::sync::{broadcast, OwnedSemaphorePermit, Semaphore};

use crate::config::Config;

/// Turns a request into the id of the user making it.
pub trait Authenticator: Send + Sync {
    fn authenticate(&self, headers: &HeaderMap) -> Option<String>;
}

/// Random bytes as lower-case hex.
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("the operating system's random generator");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every personal access token begins with this, so that secret scanners recognise one
/// (`beam_pat_[0-9a-f]{64}`) in a repository or a log.
pub const TOKEN_PREFIX: &str = "beam_pat_";

/// A new personal access token.
pub fn new_access_token() -> String {
    format!("{TOKEN_PREFIX}{}", random_hex(32))
}

/// The token of `Authorization: Bearer …`; `None` without the header, `Some(None)` if it holds anything
/// that cannot be a personal access token.
pub fn bearer(headers: &HeaderMap) -> Option<Option<&str>> {
    let header = headers.get(AUTHORIZATION)?;
    let token = header.to_str().ok().and_then(|v| v.split_once(' ')).filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer")).map(|(_, t)| t.trim());
    let well_formed = |t: &&str| t.strip_prefix(TOKEN_PREFIX).is_some_and(|r| r.len() == 64 && r.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    Some(token.filter(well_formed))
}

/// What the store keeps of a random token (invite links, access tokens), which is also how it is found:
/// how long that takes tells at most something about a hash, never about the token. A fast hash is enough: the token has 256
/// random bits, so unlike a password it cannot be guessed.
pub fn token_hash(token: &str) -> String {
    Blake2s256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

// ───────────────────────── passwords ─────────────────────────

/// argon2id with the configured cost.
pub struct Passwords {
    params: Params,
    /// A hash of a random password: verified when the user does not exist, so an unknown name
    /// takes as long as a wrong password.
    dummy: String,
    /// Each hash takes the configured memory: only [`HASHES`] at once.
    slots: Arc<Semaphore>,
}

/// Passwords hashed at the same time; the next ones wait.
const HASHES: usize = 4;

/// Shortest password accepted (OWASP ASVS 5.0 6.2.1).
pub const MIN_PASSWORD: usize = 8;
/// Longest password accepted (argon2 hashes anything, but a megabyte password is an attack).
pub const MAX_PASSWORD: usize = 1024;

impl Passwords {
    pub fn new(config: &Config) -> Result<Passwords, String> {
        let params = Params::new(config.argon2_memory_kib, config.argon2_iterations, config.argon2_parallelism, None).map_err(|e| format!("argon2: {e}"))?;
        let mut p = Passwords { params, dummy: String::new(), slots: Arc::new(Semaphore::new(HASHES)) };
        p.dummy = p.hash(&random_hex(16))?;
        Ok(p)
    }

    fn argon2(&self) -> Argon2<'static> {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params.clone())
    }

    /// Wait for the turn to hash; drop it when the hash is done.
    pub async fn turn(&self) -> OwnedSemaphorePermit {
        self.slots.clone().acquire_owned().await.expect("never closed")
    }

    /// The PHC string (`$argon2id$v=19$m=19456,t=2,p=1$…`) of `password` with a random salt.
    pub fn hash(&self, password: &str) -> Result<String, String> {
        self.argon2().hash_password(password.as_bytes()).map(|h| h.to_string()).map_err(|e| format!("argon2: {e}"))
    }

    /// Does `password` match `hash`? `None` (no such user) checks against a dummy hash and fails.
    pub fn verify(&self, password: &str, hash: Option<&str>) -> bool {
        let ok = self.argon2().verify_password(password.as_bytes(), hash.unwrap_or(&self.dummy)).is_ok();
        ok && hash.is_some()
    }

    /// Is `password` acceptable for a new account?
    pub fn check_new(password: &str) -> Result<(), String> {
        let n = password.chars().count();
        if n < MIN_PASSWORD {
            return Err(format!("the password needs at least {MIN_PASSWORD} characters"));
        }
        if password.len() > MAX_PASSWORD {
            return Err(format!("the password may have at most {MAX_PASSWORD} bytes"));
        }
        Ok(())
    }
}

// ───────────────────────── sessions ─────────────────────────

struct Session {
    user: String,
    created: Instant,
    last_seen: Instant,
}

/// Sessions that ended before their time, for the connections opened with them.
#[derive(Debug, Clone)]
enum Ended {
    Session(String),
    /// Every session of `user` except `keep`.
    User {
        user: String,
        keep: Option<String>,
    },
}

/// Hears when the session a WebSocket was opened with ends (sign-out, a new password, the account
/// disabled or deleted). A session that times out does not end its open connection.
pub struct SessionWatch {
    token: Option<String>,
    rx: broadcast::Receiver<Ended>,
}

impl SessionWatch {
    fn applies(&self, user: &str, ended: &Ended) -> bool {
        match ended {
            Ended::Session(token) => self.token.as_ref() == Some(token),
            Ended::User { user: u, keep } => u == user && (keep.is_none() || *keep != self.token),
        }
    }

    /// Completes when the session of `user` ended (or this watch fell behind: reconnecting tells).
    pub async fn ended(&mut self, user: &str) {
        loop {
            match self.rx.recv().await {
                Ok(e) if !self.applies(user, &e) => continue,
                _ => return,
            }
        }
    }

    /// Did it end already?
    pub fn has_ended(&mut self, user: &str) -> bool {
        loop {
            match self.rx.try_recv() {
                Ok(e) if !self.applies(user, &e) => continue,
                Err(broadcast::error::TryRecvError::Empty) => return false,
                _ => return true,
            }
        }
    }
}

/// Signed-in browsers, by cookie token.
pub struct Sessions {
    ended: broadcast::Sender<Ended>,
    map: Mutex<HashMap<String, Session>>,
    idle: Duration,
    absolute: Duration,
    cookie: &'static str,
    secure: bool,
    now: fn() -> Instant,
}

impl Sessions {
    pub fn new(config: &Config) -> Sessions {
        Sessions {
            ended: broadcast::channel(256).0,
            map: Mutex::new(HashMap::new()),
            idle: Duration::from_secs(config.session_idle_minutes * 60),
            absolute: Duration::from_secs(config.session_absolute_hours * 3600),
            cookie: config.cookie_name(),
            secure: config.cookie_secure,
            now: Instant::now,
        }
    }

    /// Tests: another clock.
    pub fn with_clock(mut self, now: fn() -> Instant) -> Sessions {
        self.now = now;
        self
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new session for `user`; returns its token.
    pub fn create(&self, user: &str) -> String {
        let token = random_hex(32);
        let now = (self.now)();
        let mut map = self.map();
        map.retain(|_, s| now.duration_since(s.last_seen) < self.idle && now.duration_since(s.created) < self.absolute);
        map.insert(token.clone(), Session { user: user.to_string(), created: now, last_seen: now });
        token
    }

    /// The user of a live session (and the session counts as used now).
    pub fn lookup(&self, token: &str) -> Option<String> {
        let now = (self.now)();
        let mut map = self.map();
        let s = map.get_mut(token)?;
        if now.duration_since(s.last_seen) >= self.idle || now.duration_since(s.created) >= self.absolute {
            map.remove(token);
            return None;
        }
        s.last_seen = now;
        Some(s.user.clone())
    }

    /// End a session and the connections opened with it.
    pub fn remove(&self, token: &str) {
        self.map().remove(token);
        let _ = self.ended.send(Ended::Session(token.to_string()));
    }

    /// End every session of `user` and their connections (password changed, account disabled or
    /// deleted), except the session `keep`.
    pub fn remove_user(&self, user: &str, keep: Option<&str>) {
        self.map().retain(|token, s| s.user != user || Some(token.as_str()) == keep);
        let _ = self.ended.send(Ended::User { user: user.to_string(), keep: keep.map(str::to_string) });
    }

    /// Watch the session of a request; call it before looking the session up, so no end is missed.
    pub fn watch(&self, headers: &HeaderMap) -> SessionWatch {
        SessionWatch { token: self.token(headers), rx: self.ended.subscribe() }
    }

    /// The session token in the request's cookies.
    pub fn token(&self, headers: &HeaderMap) -> Option<String> {
        headers.get_all(COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == self.cookie && !value.is_empty()).then(|| value.to_string())
        })
    }

    /// `Set-Cookie` for a new session.
    pub fn set_cookie(&self, token: &str) -> HeaderValue {
        let secure = if self.secure { "; Secure" } else { "" };
        let value = format!("{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}", self.cookie, self.absolute.as_secs());
        HeaderValue::from_str(&value).expect("a token is ASCII")
    }

    /// `Set-Cookie` that removes the cookie.
    pub fn clear_cookie(&self) -> HeaderValue {
        let secure = if self.secure { "; Secure" } else { "" };
        HeaderValue::from_str(&format!("{}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}", self.cookie)).expect("ASCII")
    }
}

impl Authenticator for Sessions {
    fn authenticate(&self, headers: &HeaderMap) -> Option<String> {
        self.lookup(&self.token(headers)?)
    }
}

// ───────────────────────── login limits ─────────────────────────

/// Failed logins in the last minute, per account and per client address (NFR SEC-4).
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, VecDeque<Instant>>>,
    per_account: usize,
    per_ip: usize,
}

const WINDOW: Duration = Duration::from_secs(60);

impl LoginLimiter {
    pub fn new(config: &Config) -> LoginLimiter {
        LoginLimiter {
            failures: Mutex::new(HashMap::new()),
            per_account: config.login_failures_per_minute as usize,
            per_ip: config.login_failures_per_ip_per_minute as usize,
        }
    }

    /// What tries are counted under. Names no account can have count as one name; an IPv6 network of
    /// 64 bits, which is what one customer gets, as one address.
    fn keys(username: &str, ip: Option<IpAddr>) -> [Option<String>; 2] {
        let name = if crate::api::check_username(username).is_ok() { username } else { "" };
        let address = ip.map(|ip| match ip.to_canonical() {
            IpAddr::V4(ip) => format!("ip:{ip}"),
            IpAddr::V6(ip) => format!("ip:{:x?}", &ip.segments()[..4]),
        });
        [Some(format!("u:{name}")), address]
    }

    /// May this try be checked at all? It counts as failed until [`LoginLimiter::passed`], so that
    /// tries sent at the same time count too.
    pub fn attempt(&self, username: &str, ip: Option<IpAddr>) -> bool {
        let now = Instant::now();
        let mut map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let keys = Self::keys(username, ip);
        for (key, max) in keys.iter().zip([self.per_account, self.per_ip]) {
            let Some(q) = key.as_ref().and_then(|k| map.get_mut(k)) else { continue };
            while q.front().is_some_and(|t| now.duration_since(*t) >= WINDOW) {
                q.pop_front();
            }
            if q.len() >= max {
                return false;
            }
        }
        if map.len() > 10_000 {
            map.retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < WINDOW));
        }
        for key in keys.into_iter().flatten() {
            map.entry(key).or_default().push_back(now);
        }
        true
    }

    /// The password of an [`LoginLimiter::attempt`] was right.
    pub fn passed(&self, username: &str, ip: Option<IpAddr>) {
        let mut map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        for key in Self::keys(username, ip).into_iter().flatten() {
            if let Some(q) = map.get_mut(&key) {
                q.pop_back();
                if q.is_empty() {
                    map.remove(&key);
                }
            }
        }
    }
}

/// Counts what someone does in a minute (requests of a user, wrong tokens from an address).
#[derive(Default)]
pub struct MinuteLimiter {
    windows: Mutex<HashMap<String, (Instant, u32)>>,
}

impl MinuteLimiter {
    /// Count one for `key`. More than `max` in this minute: `Err` with the seconds until the next.
    pub fn count(&self, key: &str, max: u32) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 10_000 {
            map.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
        }
        let (start, n) = map.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(*start) >= WINDOW {
            (*start, *n) = (now, 0);
        }
        *n = n.saturating_add(1);
        if *n <= max {
            return Ok(());
        }
        Err((WINDOW - now.duration_since(*start)).as_secs() + 1)
    }
}

// ───────────────────────── origin ─────────────────────────

/// Is the request's `Origin` one this server serves (NFR SEC-6)? With `allowed_origins`
/// configured it must be one of them; otherwise its host and port must be the `Host` the request
/// was sent to. `None`: the request has no `Origin` (not sent by a browser).
pub fn origin_allowed(headers: &HeaderMap, config: &Config) -> Option<bool> {
    let origin = headers.get(ORIGIN)?.to_str().ok()?.trim_end_matches('/');
    if !config.allowed_origins.is_empty() {
        return Some(config.allowed_origins.iter().any(|o| o.trim_end_matches('/').eq_ignore_ascii_case(origin)));
    }
    let host = headers.get(axum::http::header::HOST).and_then(|h| h.to_str().ok());
    let authority = origin.split_once("://").map(|(_, rest)| rest);
    Some(matches!((authority, host), (Some(a), Some(h)) if a.eq_ignore_ascii_case(h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static OFFSET: AtomicU64 = AtomicU64::new(0);
    fn clock() -> Instant {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *START.get_or_init(Instant::now) + Duration::from_secs(OFFSET.load(Ordering::SeqCst))
    }

    #[test]
    fn sign_ins_are_counted_by_name_and_network() {
        let l = LoginLimiter::new(&Config { login_failures_per_minute: 2, login_failures_per_ip_per_minute: 4, ..Config::default() });
        let ip = |s: &str| Some(s.parse::<IpAddr>().unwrap());
        // The right password takes the try back.
        for _ in 0..10 {
            assert!(l.attempt("anna", ip("10.0.0.1")));
            l.passed("anna", ip("10.0.0.1"));
        }
        assert!(l.failures.lock().unwrap().is_empty());
        // All that is no user name is one name, and refused tries leave nothing behind.
        for i in 0..100 {
            assert_eq!(l.attempt(&format!("{i} {}", "x".repeat(1000)), None), i < 2);
        }
        assert_eq!(l.failures.lock().unwrap().len(), 1);
        // One IPv6 network is one address; an IPv4 address is itself in either form.
        for i in 0..6 {
            assert_eq!(l.attempt(&format!("u{i}"), ip(&format!("2001:db8:1:2::{i}"))), i < 4);
        }
        assert!(l.attempt("u9", ip("2001:db8:1:3::1")));
        assert_eq!(LoginLimiter::keys("a", ip("::ffff:10.0.0.1")), LoginLimiter::keys("a", ip("10.0.0.1")));
    }

    #[test]
    fn sessions_end_after_idle_and_absolute_timeouts() {
        let s = Sessions::new(&Config::default()).with_clock(clock);
        let token = s.create("u1");
        assert_eq!(s.lookup(&token).as_deref(), Some("u1"));
        // Used every 20 minutes: alive past the idle timeout…
        for _ in 0..40 {
            OFFSET.fetch_add(20 * 60, Ordering::SeqCst);
            if OFFSET.load(Ordering::SeqCst) >= 12 * 3600 {
                break;
            }
            assert_eq!(s.lookup(&token).as_deref(), Some("u1"));
        }
        // …but not past the absolute one.
        assert_eq!(s.lookup(&token), None);
        let idle = s.create("u2");
        OFFSET.fetch_add(31 * 60, Ordering::SeqCst);
        assert_eq!(s.lookup(&idle), None);
    }

    #[test]
    fn the_cookie_is_host_prefixed_secure_http_only_and_lax() {
        let s = Sessions::new(&Config::default());
        let token = s.create("u1");
        let cookie = s.set_cookie(&token).to_str().unwrap().to_string();
        assert!(cookie.starts_with(&format!("__Host-beam={token}; Path=/;")), "{cookie}");
        for part in ["HttpOnly", "SameSite=Lax", "Secure", "Max-Age=43200"] {
            assert!(cookie.contains(part), "{cookie} lacks {part}");
        }
        assert!(!cookie.contains("Domain"));
        let mut headers = HeaderMap::new();
        headers.insert(COOKIE, HeaderValue::from_str(&format!("other=1; __Host-beam={token}")).unwrap());
        assert_eq!(s.authenticate(&headers).as_deref(), Some("u1"));
        s.remove(&token);
        assert_eq!(s.authenticate(&headers), None);
        let dev = Sessions::new(&Config { cookie_secure: false, ..Config::default() });
        let cookie = dev.set_cookie("t").to_str().unwrap().to_string();
        assert!(cookie.starts_with("beam=t;") && !cookie.contains("Secure"), "{cookie}");
    }

    #[test]
    fn passwords_are_argon2id_at_owasp_cost_and_unknown_users_fail() {
        let p = Passwords::new(&Config::default()).unwrap();
        let hash = p.hash("correct horse").unwrap();
        assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{hash}");
        assert!(p.verify("correct horse", Some(&hash)));
        assert!(!p.verify("wrong horse", Some(&hash)));
        assert!(!p.verify("correct horse", None));
        assert!(Passwords::check_new("short").is_err());
        assert!(Passwords::check_new("long enough").is_ok());
    }

    #[test]
    fn logins_are_limited_per_account_and_per_address() {
        let l = LoginLimiter::new(&Config::default());
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        for _ in 0..5 {
            assert!(l.attempt("anna", Some(ip)));
        }
        assert!(!l.attempt("anna", Some("10.0.0.2".parse().unwrap())));
        for i in 0..15 {
            assert!(l.attempt(&format!("user{i}"), Some(ip)));
        }
        assert!(!l.attempt("carl", Some(ip)));
        assert!(l.attempt("carl", Some("10.0.0.3".parse().unwrap())));
    }

    #[test]
    fn a_bearer_token_has_the_prefix_and_64_hex_digits() {
        let read = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(AUTHORIZATION, HeaderValue::from_str(v).unwrap());
            bearer(&h).unwrap().map(str::to_string)
        };
        let token = new_access_token();
        assert_eq!(read(&format!("Bearer {token}")), Some(token.clone()));
        assert_eq!(read(&format!("bearer  {token}")), Some(token.clone()));
        let upper = format!("Bearer {}", token.to_uppercase());
        for wrong in [&token, "Bearer", "Bearer ", "Basic abc", &format!("Bearer {token}0"), &format!("Bearer {}", &token[..60]), &upper] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        assert!(bearer(&HeaderMap::new()).is_none());
    }

    #[test]
    fn a_minute_has_so_many_requests_per_key() {
        let l = MinuteLimiter::default();
        assert!((0..3).all(|_| l.count("anna", 3).is_ok()));
        assert!((1..=60).contains(&l.count("anna", 3).unwrap_err()));
        assert!(l.count("bob", 3).is_ok());
    }

    #[test]
    fn the_origin_must_be_the_host_or_a_configured_one() {
        let mut h = HeaderMap::new();
        h.insert(axum::http::header::HOST, HeaderValue::from_static("beam.example:8080"));
        let c = Config::default();
        assert_eq!(origin_allowed(&h, &c), None);
        h.insert(ORIGIN, HeaderValue::from_static("http://beam.example:8080"));
        assert_eq!(origin_allowed(&h, &c), Some(true));
        h.insert(ORIGIN, HeaderValue::from_static("https://evil.example"));
        assert_eq!(origin_allowed(&h, &c), Some(false));
        let c = Config { allowed_origins: vec!["https://evil.example".into()], ..Config::default() };
        assert_eq!(origin_allowed(&h, &c), Some(true));
        h.insert(ORIGIN, HeaderValue::from_static("http://beam.example:8080"));
        assert_eq!(origin_allowed(&h, &c), Some(false));
    }
}
