use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode as Code},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
use std::{
    collections::HashMap as Map,
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Instant,
};
use uuid::Uuid;
mod auth;
mod container;
#[cfg(feature = "jellyfin-import")]
mod import;
mod library;
#[cfg(feature = "live-tv")]
mod live;
mod search;
mod subtitle;
type Result<T = Response> = std::result::Result<T, Code>;
type App = Arc<Server>;
const BAD: Code = Code::BAD_REQUEST;
const DENY: Code = Code::FORBIDDEN;
const NO: Code = Code::UNAUTHORIZED;
const MISS: Code = Code::NOT_FOUND;
const ERR: Code = Code::INTERNAL_SERVER_ERROR;
fn id() -> String {
    Uuid::new_v4().simple().to_string()
}
fn hash(s: &str) -> String {
    hash_bytes(s.as_bytes())
}
fn hash_bytes(input: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(input) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}
// 128-bit HMAC-SHA256 tag (RFC 2104) keyed with the installation secret.
fn keyed_tag(secret: &str, input: &str) -> String {
    use std::fmt::Write;
    let mut block = [0u8; 64];
    let key = secret.as_bytes();
    if key.len() > block.len() {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= block[i];
        opad[i] ^= block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(input.as_bytes());
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let mut hex = String::with_capacity(32);
    for byte in &outer.finalize()[..16] {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}
fn ok(v: V) -> Result {
    Ok(Json(v).into_response())
}
fn empty() -> Result {
    Ok(Code::NO_CONTENT.into_response())
}
fn page(items: Vec<V>, r: &Call) -> Result {
    let total = items.len();
    let start = r.num("startindex").unwrap_or(0);
    ok(json!({
        "Items": items.into_iter().skip(start).take(r.num("limit").unwrap_or(total)).collect::<Vec<_>>(),
        "TotalRecordCount": total,
        "StartIndex": start
    }))
}
#[derive(Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
struct AndroidApp {
    package_name: String,
    sha256_cert_fingerprints: Vec<String>,
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Config {
    scan_interval_seconds: u32,
    request_inventory: bool,
    genre_rules_file: Option<PathBuf>,
    #[serde(skip)]
    genre_rules: Option<library::genres::Rules>,
    movies: Vec<PathBuf>,
    shows: Vec<PathBuf>,
    state: PathBuf,
    origin: String,
    api_key: String,
    listen: String,
    apple_app_ids: Vec<String>,
    android_apps: Vec<AndroidApp>,
    #[cfg(feature = "oidc")]
    oidc: Option<auth::Oidc>,
    #[cfg(feature = "live-tv")]
    tuner: live::Config,
    #[cfg(not(feature = "live-tv"))]
    #[serde(rename = "tuner")]
    _tuner: DisabledTuner,
    #[cfg(not(feature = "oidc"))]
    #[serde(rename = "oidc")]
    _oidc: Option<()>,
}
impl Config {
    fn live_only(&self) -> bool {
        #[cfg(feature = "live-tv")]
        return self.movies.is_empty() && self.shows.is_empty() && !self.tuner.playlists.is_empty();
        #[cfg(not(feature = "live-tv"))]
        false
    }
    fn validate(&self) -> std::result::Result<(), String> {
        #[cfg(feature = "live-tv")]
        if !self.tuner.playlist_slots.is_empty()
            && self.tuner.playlist_slots.len() != self.tuner.playlists.len()
        {
            return Err("provide one playlist_slots entry per playlist".into());
        }
        for app_id in &self.apple_app_ids {
            if !is_valid_apple_app_id(app_id) {
                return Err("invalid apple_app_ids entry".into());
            }
        }
        for app in &self.android_apps {
            if !is_valid_android_package(&app.package_name)
                || app.sha256_cert_fingerprints.is_empty()
            {
                return Err("invalid android_apps entry".into());
            }
            for fp in &app.sha256_cert_fingerprints {
                if parse_android_fingerprint(fp).is_none() {
                    return Err("invalid android_apps sha256_cert_fingerprints entry".into());
                }
            }
        }
        if !self.origin.is_empty() && self.origin.ends_with('/') {
            return Err("origin must not have a trailing slash".into());
        }
        Ok(())
    }

    // Convert colon-hex SHA-256 signing fingerprints into Android Credential Manager WebAuthn origins.
    fn android_origins(&self) -> Vec<String> {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        self.android_apps
            .iter()
            .flat_map(|app| &app.sha256_cert_fingerprints)
            .filter_map(|fp| {
                let bytes = parse_android_fingerprint(fp)?;
                Some(format!(
                    "android:apk-key-hash:{}",
                    URL_SAFE_NO_PAD.encode(bytes)
                ))
            })
            .collect()
    }
}
fn is_valid_apple_app_id(app_id: &str) -> bool {
    let Some((team, bundle)) = app_id.split_once('.') else {
        return false;
    };
    let valid_team = team.len() == 10
        && team
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let valid_bundle = bundle.contains('.')
        && bundle.split('.').all(|seg| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    valid_team && valid_bundle
}
fn is_valid_android_package(pkg: &str) -> bool {
    pkg.contains('.')
        && pkg.split('.').all(|seg| {
            let mut bytes = seg.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}
fn parse_android_fingerprint(fp: &str) -> Option<[u8; 32]> {
    if !fp.is_ascii() {
        return None;
    }
    let hex_bytes: Vec<u8> = if fp.contains(':') {
        let parts: Vec<&str> = fp.split(':').collect();
        if parts.len() != 32
            || !parts
                .iter()
                .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return None;
        }
        parts.into_iter().flat_map(str::bytes).collect()
    } else if fp.len() == 64 && fp.bytes().all(|b| b.is_ascii_hexdigit()) {
        fp.as_bytes().to_vec()
    } else {
        return None;
    };
    let mut bytes = [0u8; 32];
    for (i, slot) in bytes.iter_mut().enumerate() {
        let pair = std::str::from_utf8(&hex_bytes[i * 2..i * 2 + 2]).ok()?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(bytes)
}
// Accept the same inactive configuration in every build. Reject active
// settings for absent islands instead of silently ignoring them.
#[cfg(not(feature = "live-tv"))]
#[derive(Default, Deserialize)]
struct DisabledTuner {
    #[serde(default, rename = "playlists")]
    _playlists: [String; 0],
    #[serde(default, rename = "guides")]
    _guides: [String; 0],
}
// Errors never echo serde text or config values, which can hold secrets.
fn parse_config(raw: &[u8]) -> std::result::Result<Config, String> {
    let mut cfg: Config = serde_json::from_slice(raw).map_err(|_| match disabled_feature(raw) {
        Some(feature) => {
            format!("configuration enables {feature}, which requires the '{feature}' Cargo feature")
        }
        None => "invalid configuration".into(),
    })?;
    cfg.validate()?;
    if let Some(path) = &cfg.genre_rules_file {
        let bytes = fs::read(path).map_err(|_| "cannot read genre rules")?;
        cfg.genre_rules = Some(library::genres::Rules::parse(&bytes).ok_or("invalid genre rules")?);
    }
    if (1..60).contains(&cfg.scan_interval_seconds) {
        return Err("scan interval must be zero or at least 60 seconds".into());
    }
    Ok(cfg)
}
// Name an absent feature whose settings the file activates.
fn disabled_feature(raw: &[u8]) -> Option<&'static str> {
    let v: V = serde_json::from_slice(raw).ok()?;
    let _ = &v;
    #[cfg(not(feature = "oidc"))]
    if v.get("oidc").is_some_and(|o| !o.is_null()) {
        return Some("oidc");
    }
    // Only sources activate the tuner. Slots, mapping and user agent alone do not.
    #[cfg(not(feature = "live-tv"))]
    if ["playlists", "guides"].iter().any(|k| {
        v.get("tuner")
            .and_then(|t| t.get(k))
            .and_then(V::as_array)
            .is_some_and(|a| !a.is_empty())
    }) {
        return Some("live-tv");
    }
    None
}
pub(crate) struct PlaybackSession {
    pub(crate) updated: Instant,
    pub(crate) uid: String,
    pub(crate) session: V,
    pub(crate) item_key: String,
    pub(crate) state: auth::WatchState,
}
struct Server {
    cfg: Config,
    db: Mutex<auth::Db>,
    auth: auth::Auth,
    tag_key: String,
    api_key_hash: String,
    // Requests take a cheap snapshot and borrow from it.
    items: RwLock<Arc<library::Catalog>>,
    // Canonical directory of imported artwork.
    artwork: PathBuf,
    #[cfg(feature = "live-tv")]
    live: live::Live,
    sessions: Mutex<Map<String, PlaybackSession>>,
    // Held for the whole of each scan. Scans never overlap.
    refresh: Arc<tokio::sync::Mutex<()>>,
    art: library::Art,
    subs: library::Subs,
    // Scans running now and the most ever running at once.
    #[cfg(test)]
    scans: [std::sync::atomic::AtomicUsize; 2],
    // Tests hold this to keep a scan paused.
    #[cfg(test)]
    scan_gate: Mutex<()>,
}
impl Server {
    fn new(mut cfg: Config) -> App {
        if cfg.origin.is_empty() {
            cfg.origin = "https://tv.example.com".into()
        }
        if cfg.state.as_os_str().is_empty() {
            cfg.state = "corrosion.db".into()
        }
        assert!(
            cfg.api_key.len() >= 24,
            "Set a random api_key of at least 24 characters"
        );
        let db = auth::Db::load(&cfg.state);
        let tag_key = db.tag_key.clone();
        #[cfg(feature = "live-tv")]
        let live = live::Live::new(&cfg.tuner, cfg.live_only(), tag_key.clone());
        #[cfg(feature = "live-tv")]
        if let Some(slots) = db.tuner_slots {
            live.set_slots(slots)
        }
        // Start from the persisted index; probe and NFO caches stream only during scans.
        let mut items = if cfg.live_only() {
            vec![]
        } else {
            library::load_items(&cfg, &tag_key)
        };
        if let Some(rules) = &cfg.genre_rules {
            rules.apply(&mut items);
        }
        let api_key_hash = hash(&cfg.api_key);
        let extra_origins = cfg.android_origins();
        Arc::new(Self {
            auth: auth::Auth::new(&cfg.origin, &extra_origins),
            tag_key,
            api_key_hash,
            items: RwLock::new(Arc::new(library::Catalog::new(items))),
            artwork: library::artwork_root(&cfg.state),
            art: library::Art::new(&cfg.state),
            subs: library::Subs::new(&cfg.state),
            #[cfg(feature = "live-tv")]
            live,
            db: Mutex::new(db),
            cfg,
            sessions: Mutex::default(),
            refresh: Default::default(),
            #[cfg(test)]
            scans: Default::default(),
            #[cfg(test)]
            scan_gate: Default::default(),
        })
    }
    // Blocking. Reprobe only new or changed files, then persist the index.
    fn scan_now(&self) {
        #[cfg(test)]
        let _count = tests::Count::new(&self.scans);
        #[cfg(test)]
        drop(self.scan_gate.lock().unwrap());
        let start = Instant::now();
        let (cache, nfos) = library::load_scan_caches(&self.cfg);
        let scan = {
            let prev = self.items.read().unwrap().clone();
            let imported = library::Imported::load(&self.cfg.state);
            let (movies, shows) = (&self.cfg.movies, &self.cfg.shows);
            let mut scan = library::scan_libraries(
                (movies, shows),
                &cache,
                &nfos,
                &prev,
                &imported,
                &self.tag_key,
                self.cfg.request_inventory,
            );
            if let Some(rules) = &self.cfg.genre_rules {
                rules.retain_movie_genres(&mut scan.items, &prev);
            }
            scan
        };
        drop((cache, nfos));
        let save_err = library::save(&self.cfg, &scan)
            .err()
            .map(|e| format!("{:?}", e.kind()));
        let saved = save_err.is_none();
        let inventory = self
            .cfg
            .request_inventory
            .then(|| scan.inventory(start))
            .flatten();
        let library::Scan {
            complete: _,
            mut items,
            probes,
            nfos,
            probed,
            nfo_read,
            unreadable,
        } = scan;
        // Free probe and NFO caches before building the new catalog.
        drop((probes, nfos));
        if let Some(rules) = &self.cfg.genre_rules {
            rules.apply(&mut items);
        }
        let item_count = items.len();
        let next = Arc::new(library::Catalog::new(items).with_inventory(inventory));
        let old = {
            let mut cur = self.items.write().unwrap();
            std::mem::replace(&mut *cur, next)
        };
        // Drop the replaced catalog outside the write lock so readers aren't blocked.
        drop(old);
        eprintln!(
            "{}",
            json!({"time":chrono::Utc::now().to_rfc3339(),"event":"library_scan",
                "items":item_count,"probed":probed,"nfo_read":nfo_read,
                "cache_saved":saved,"cache_error":save_err,"unreadable_roots":unreadable,
                "latency_ms":start.elapsed().as_millis()})
        );
    }
    // The scan owns the lock guard. A dropped caller cannot release it early.
    fn spawn_scan(
        self: &App,
        guard: tokio::sync::OwnedMutexGuard<()>,
    ) -> tokio::task::JoinHandle<()> {
        let app = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            app.scan_now()
        })
    }
    // Wait for any scan in progress, then run another.
    async fn rescan(self: &App) -> Result<()> {
        if self.cfg.live_only() {
            return Ok(());
        }
        let guard = self.refresh.clone().lock_owned().await;
        self.spawn_scan(guard).await.map_err(|_| ERR)
    }
    fn live_enabled(&self) -> bool {
        #[cfg(feature = "live-tv")]
        return !self.cfg.tuner.playlists.is_empty();
        #[cfg(not(feature = "live-tv"))]
        false
    }
    // Live TV has no ratings, so parental caps and imported restrictions block all of it.
    #[cfg(feature = "live-tv")]
    fn live_access(&self, uid: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        match db.users.get(uid) {
            Some(u) if u.live_access() => Ok(()),
            _ => Err(DENY),
        }
    }
    fn admin(&self, r: &Call, uid: &str) -> Result<()> {
        if self.db.lock().unwrap().admin_session(self, r, uid) {
            Ok(())
        } else {
            Err(DENY)
        }
    }
    fn oidc_enabled(&self) -> bool {
        #[cfg(feature = "oidc")]
        return self.cfg.oidc.is_some();
        #[cfg(not(feature = "oidc"))]
        false
    }
    fn playback(&self, db: &auth::Db) -> Vec<V> {
        let active: Vec<(V, String, String, auth::WatchState)> = {
            let mut s = self.sessions.lock().unwrap();
            s.retain(|_, ps| ps.updated.elapsed().as_secs() < 120);
            s.values()
                .map(|ps| {
                    (
                        ps.session.clone(),
                        ps.uid.clone(),
                        ps.item_key.clone(),
                        ps.state.clone(),
                    )
                })
                .collect()
        };
        #[cfg(feature = "live-tv")]
        let mut sessions = self.live.sessions();
        #[cfg(not(feature = "live-tv"))]
        let mut sessions = Vec::new();
        if !active.is_empty() {
            let all = self.items.read().unwrap().clone();
            for (mut session, uid, item_key, state) in active {
                let Some(user) = db.users.get(&uid) else {
                    continue;
                };
                let Some(item) = all.at(&item_key).map(|i| &all[i]) else {
                    continue;
                };
                if !item.allowed(user.cap) {
                    continue;
                }
                session["NowPlayingItem"] = item.to_value_with_user_data(&all, &state);
                sessions.push(session);
            }
        }
        sessions
    }
    fn listen_addr(&self) -> &str {
        if self.cfg.listen.is_empty() {
            "127.0.0.1:8096"
        } else {
            &self.cfg.listen
        }
    }
    fn router(self: App) -> Router {
        Router::new().fallback(handle).with_state(self)
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    let raw = fs::read(args.next().expect(
        "usage: corrosion CONFIG [setup-code|import|import-metadata jellyfin.db [METADATA_DIR]|import-passwords jellyfin.db|import-devices jellyfin.db]",
    ))
    .expect("read config");
    let cfg = parse_config(&raw).unwrap_or_else(|e| panic!("{e}"));
    let cmd = args.next();
    if cmd.as_deref() == Some("setup-code") {
        std::process::exit(setup_code(Server::new(cfg)));
    }
    #[cfg(not(feature = "jellyfin-import"))]
    if cmd.is_some() {
        eprintln!(
            "usage: corrosion CONFIG [setup-code] (import requires the jellyfin-import feature)"
        );
        std::process::exit(2);
    }
    let app = Server::new(cfg);
    #[cfg(feature = "jellyfin-import")]
    if let Some(cmd) = cmd {
        let db = args.next().expect("database path");
        // The Jellyfin metadata folder, when the database is a copy elsewhere.
        let metadata = args.next().map(PathBuf::from);
        let metadata = metadata.as_deref();
        if cmd == "import-devices" {
            let report = import::devices(&app, &db).expect("import failed");
            println!("{}", json!(report));
            return;
        }
        if cmd == "import-passwords" {
            let report = import::passwords(&app, &db).expect("import failed");
            println!("{}", json!(report));
            return;
        }
        let report = match cmd.as_str() {
            // Scan first so watch state matches current files and the next start is warm.
            "import" => {
                app.scan_now();
                import::run(&app, &db, metadata)
            }
            // Repeatable. Never touches users, devices or watch state, so it
            // is safe beside a running server, which applies it on its next scan.
            "import-metadata" => import::metadata(&app, &db, metadata),
            _ => panic!(
                "usage: corrosion CONFIG [import|import-metadata jellyfin.db [METADATA_DIR]|import-passwords jellyfin.db|import-devices jellyfin.db]"
            ),
        }
        .expect("import failed");
        println!("{}", json!(report));
        return;
    }
    run_runtime(async move {
        let listener = tokio::net::TcpListener::bind(app.listen_addr())
            .await
            .expect("bind");
        start(app, listener).await;
    });
}
fn run_runtime(fut: impl std::future::Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build runtime");
    runtime.block_on(fut);
    // Abandon in-flight spawn_blocking work (scans, EPG parsing, media/image I/O)
    // instead of blocking indefinitely in Runtime::drop after drain and state flush.
    runtime.shutdown_background();
}
// A running server never rereads state, and its next write would drop the code.
fn setup_code(app: App) -> i32 {
    if std::net::TcpListener::bind(app.listen_addr()).is_err() {
        eprintln!(
            "Corrosion is running on {}. Stop it, or POST /auth/setup-code from this host.",
            app.listen_addr()
        );
        return 1;
    }
    match auth::change(&app, auth::Db::mint_setup) {
        Ok(code) => {
            println!("{code}");
            0
        }
        Err(DENY) => {
            eprintln!("The administrator already has a passkey. Setup codes are closed.");
            1
        }
        Err(_) => {
            eprintln!("cannot write state");
            1
        }
    }
}
async fn periodic_scan(server: std::sync::Weak<Server>, interval: Duration) {
    loop {
        tokio::time::sleep(interval).await;
        let Some(app) = server.upgrade() else { break };
        if let Ok(guard) = app.refresh.clone().try_lock_owned()
            && app.spawn_scan(guard).await.is_err()
        {
            eprintln!("periodic library scan failed");
        }
    }
}

const SHUTDOWN_DRAIN: Duration = Duration::from_secs(5);

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

// Serve at once from the persisted index. The first scan runs in the
// background and holds the refresh lock, so /Library/Refresh waits for it.
async fn start(app: App, listener: tokio::net::TcpListener) {
    serve(app, listener, shutdown_signal(), SHUTDOWN_DRAIN).await;
}

async fn serve(
    app: App,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    drain: Duration,
) {
    if !app.cfg.live_only() {
        let guard = app.refresh.clone().lock_owned().await;
        app.spawn_scan(guard);
    }
    let seconds = app.cfg.scan_interval_seconds;
    let periodic = (!app.cfg.live_only() && seconds > 0).then(|| {
        tokio::spawn(periodic_scan(
            Arc::downgrade(&app),
            Duration::from_secs(seconds.into()),
        ))
    });
    #[cfg(feature = "live-tv")]
    let live_refresh = app.live_enabled().then(|| {
        let bg = Arc::downgrade(&app);
        tokio::spawn(async move {
            let mut failures = 0;
            loop {
                let Some(bg) = bg.upgrade() else { break };
                failures = if bg.live.refresh().await.is_ok() {
                    0
                } else {
                    failures + 1
                };
                drop(bg);
                tokio::time::sleep(live::retry_after(failures)).await;
            }
        })
    });
    use axum::serve::ListenerExt;
    use std::future::IntoFuture;
    // Probe idle connections, so a client that vanished without FIN or RST
    // (sleep, lost Wi-Fi) is closed in about a minute, not two hours.
    let probes = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(30))
        .with_interval(Duration::from_secs(10))
        .with_retries(3);
    let listener = listener.tap_io(move |tcp| {
        let _ = socket2::SockRef::from(&*tcp).set_tcp_keepalive(&probes);
    });
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let signal = async move {
        shutdown.await;
        let _ = stop_tx.send(());
    };
    let mut server = std::pin::pin!(
        axum::serve(
            listener,
            app.clone()
                .router()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(signal)
        .into_future()
    );
    tokio::select! {
        res = &mut server => {
            res.unwrap();
        }
        _ = stop_rx => {
            #[cfg(feature = "live-tv")]
            app.live.close_all();
            match tokio::time::timeout(drain, &mut server).await {
                Ok(res) => res.unwrap(),
                Err(_) => eprintln!("shutdown drain timed out; forcing exit"),
            }
        }
    }
    if let Some(task) = periodic {
        task.abort();
    }
    #[cfg(feature = "live-tv")]
    if let Some(task) = live_refresh {
        task.abort();
    }
    if auth::shutdown_flush(&app).await.is_err() {
        eprintln!("cannot flush state on shutdown");
    }
}
const ADMIN: &str = "fe33aa1c45244eff8b212fe6dbd319cb";

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    if !bytes.contains(&b'%') {
        return s.to_owned();
    }
    let hex = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

// Decode only the MediaBrowser scheme. Commas inside quotes belong to the value.
fn browser_fields(h: &HeaderMap) -> Map<String, String> {
    let mut fields = Map::new();
    for name in ["authorization", "x-emby-authorization"] {
        // Device names such as "Isaac’s Mac mini" arrive as UTF-8, which `to_str` rejects.
        let Some(raw) = h
            .get(name)
            .and_then(|x| std::str::from_utf8(x.as_bytes()).ok())
        else {
            continue;
        };
        let Some((scheme, mut rest)) = raw.trim().split_once(char::is_whitespace) else {
            continue;
        };
        if !scheme.eq_ignore_ascii_case("MediaBrowser") {
            continue;
        }
        while !rest.trim().is_empty() {
            let Some((key, value)) = rest.trim_start().split_once('=') else {
                return Map::new();
            };
            let mut out = String::new();
            if let Some(quoted) = value.trim_start().strip_prefix('"') {
                let mut chars = quoted.chars();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => {
                            if let Some(c) = chars.next() {
                                out.push(c)
                            } else {
                                return Map::new();
                            }
                        }
                        Some(c) => out.push(c),
                        None => return Map::new(),
                    }
                }
                let tail = chars.as_str().trim_start();
                if !tail.is_empty() && !tail.starts_with(',') {
                    return Map::new();
                }
                rest = tail.strip_prefix(',').unwrap_or("");
            } else {
                let (plain, tail) = value.split_once(',').unwrap_or((value, ""));
                out.push_str(plain.trim());
                rest = tail;
            }
            let k = key.trim().to_ascii_lowercase();
            let val = if k == "token" {
                out
            } else {
                percent_decode(&out)
            };
            fields.entry(k).or_insert(val);
        }
    }
    fields
}
// Trust X-Real-IP only from the local reverse proxy, which marks public traffic.
// Without connection info (in-process tests), assume loopback.
fn client_ip(peer: Option<IpAddr>, h: &HeaderMap) -> IpAddr {
    let peer = peer.map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |ip| ip.to_canonical());
    if peer.is_loopback()
        && h.get_all("x-corrosion-public")
            .iter()
            .any(|v| !v.is_empty())
        && let Some(ip) = h
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        return ip.to_canonical();
    }
    peer
}
// A __Host- cookie cannot be set by a sibling subdomain or over plain HTTP.
fn session_cookie_name(origin: &str) -> &'static str {
    if origin.starts_with("https://") {
        "__Host-session"
    } else {
        "session"
    }
}
#[cfg(feature = "oidc")]
fn oidc_cookie_name(origin: &str) -> &'static str {
    if origin.starts_with("https://") {
        "__Host-oidc"
    } else {
        "oidc"
    }
}
fn session_id(token: &str) -> String {
    hash(&format!("session/{token}"))[..32].to_owned()
}
struct Call {
    fields: Map<String, String>,
    method: String,
    path: String,
    q: Map<String, String>,
    body: V,
    h: HeaderMap,
    ip: IpAddr,
    sess: &'static str,
}
impl Call {
    fn get(&self, k: &str) -> &str {
        self.q.get(k).map(String::as_str).unwrap_or("")
    }
    fn item_id(&self) -> Option<&str> {
        self.body["ItemId"]
            .as_str()
            .or_else(|| self.body["itemId"].as_str())
            .or_else(|| self.q.get("itemid").map(String::as_str))
    }
    fn num(&self, k: &str) -> Option<usize> {
        self.get(k).parse().ok()
    }
    fn header(&self, k: &str) -> &str {
        self.h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("")
    }
    fn field(&self, k: &str) -> &str {
        self.fields
            .get(&k.to_ascii_lowercase())
            .map_or("", String::as_str)
    }
    fn session(&self, uid: &str, token: &str) -> V {
        let session = session_id(token);
        let field = |k, default: String| {
            if self.field(k).is_empty() {
                default
            } else {
                self.field(k).to_string()
            }
        };
        let now = chrono::Utc::now().to_rfc3339();
        json!({"Id":session,"UserId":uid,"ServerId":info()["Id"],
            "Client":field("Client","Corrosion".into()),"DeviceId":field("DeviceId",session.clone()),
            "DeviceName":field("Device","Browser".into()),"ApplicationVersion":self.field("Version"),
            "PlayableMediaTypes":[],"LastActivityDate":now,"LastPlaybackCheckIn":now,
            "IsActive":true,"SupportsMediaControl":false,"SupportsRemoteControl":false,
            "HasCustomDeviceName":false,"SupportedCommands":[],
            "PlayState":{"PositionTicks":0,"CanSeek":false,"IsPaused":false,"IsMuted":false,
                "RepeatMode":"RepeatNone","PlaybackOrder":"Default"},
            "NowPlayingItem":null})
    }
    fn token(&self) -> &str {
        [
            self.field("Token"),
            self.header("x-emby-token"),
            self.header("x-mediabrowser-token"),
            self.header("authorization")
                .strip_prefix("Bearer ")
                .unwrap_or(""),
            self.get("api_key"),
            self.get("accesstoken"),
            self.session_cookie(),
        ]
        .into_iter()
        .find(|x| !x.is_empty())
        .unwrap_or("")
    }
    fn cookie(&self, name: &str) -> &str {
        self.header("cookie")
            .split(';')
            .filter_map(|s| s.trim().split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v)
            .unwrap_or("")
    }
    fn session_cookie(&self) -> &str {
        self.cookie(self.sess)
    }
    // Set by the public reverse proxy on every request it forwards.
    fn public(&self) -> bool {
        self.h
            .get_all("x-corrosion-public")
            .iter()
            .any(|v| !v.is_empty())
    }
}
fn telemetry(r: &Call) -> V {
    // Only emit known vocabulary. Never record an arbitrary path or client-supplied identifier.
    let route = r
        .path
        .split('/')
        .map(|s| match s {
            "Items"
            | "Users"
            | "LiveTv"
            | "Channels"
            | "Programs"
            | "Videos"
            | "PlaybackInfo"
            | "stream"
            | "original"
            | "Download"
            | "Sessions"
            | "Playing"
            | "Stopped"
            | "Progress"
            | "QuickConnect"
            | "Connect"
            | "Initiate"
            | "Authorize"
            | "AuthenticateByName"
            | "AuthenticateWithQuickConnect"
            | "System"
            | "Info"
            | "Public"
            | "health"
            | "Library"
            | "Media"
            | "Updated"
            | "Refresh"
            | "Images"
            | "LiveStreams"
            | "Better"
            | "Open"
            | "Close"
            | "live.m3u8"
            | "auth"
            | "account"
            | "tuner"
            | "oidc"
            | "invite"
            | "invites"
            | "admin"
            | "inspect"
            | "start"
            | "finish"
            | "login"
            | "passkey"
            | "setup"
            | "setup-code"
            | ".well-known"
            | "apple-app-site-association"
            | "assetlinks.json"
            | "Views"
            | "UserViews"
            | "Latest"
            | "Resume"
            | "Shows"
            | "Search"
            | "Hints"
            | "UserItems"
            | "UserPlayedItems"
            | "UserFavoriteItems"
            | "Genres"
            | "Counts"
            | "Filters"
            | "Filters2"
            | "Years"
            | "FavoriteItems"
            | "PlayedItems"
            | "Movies"
            | "Recommendations"
            | "Seasons"
            | "Episodes"
            | "NextUp"
            | "Similar"
            | "Subtitles"
            | "master.m3u8"
            | "main.m3u8"
            | "hls1"
            | "segments"
            | "Status"
            | "Recommended"
            | "ActiveEncodings"
            | "DisplayPreferences"
            | "livetv"
            | "usersettings"
            | "Capabilities"
            | "Full"
            | "Me"
            | "Enabled"
            | "Branding"
            | "Configuration"
            | "ClientLog"
            | "Document"
            | "Ping"
            | "socket"
            | "" => s,
            _ => "{id}",
        })
        .collect::<Vec<_>>()
        .join("/");
    let label = |k| match r.field(k) {
        client @ ("Swiftfin"
        | "Infuse"
        | "Jellyfin Media Player"
        | "Jellyfin Web"
        | "Jellyfin for Android TV"
        | "Moonfin for Android TV"
        | "Moonfin for tvOS"
        | "Moonfin for Android"
        | "Moonfin for iOS"
        | "Moonfin for macOS"
        | "Moonfin for Windows"
        | "Moonfin for Linux"
        | "Moonfin for Web"
        | "Findroid"
        | "Streamyfin")
            if k == "Client" =>
        {
            client
        }
        "Roku"
        | "Jellyfin Roku"
        | "Android TV"
        | "Jellyfin Android TV"
        | "Apple TV"
        | "Jellyfin iOS"
        | "iPhone"
        | "Android"
        | "Neptune"
        | "Channels"
        | "TellyFlip"
        | "Moonfin"
        | "Corrosion Web"
        | "Corrosion tvOS"
        | "Corrosion iOS"
        | "Corrosion macOS"
        | "Corrosion Android TV" => r.field(k),
        _ => "other",
    };
    let version = r.field("Version");
    json!({
        "time": chrono::Utc::now().to_rfc3339(),
        "method": match r.method.as_str(){"GET"|"POST"|"HEAD"|"DELETE"=>&r.method,_=>"other"},
        "route": route,
        "client": label("Client"),
        "device": label("Device"),
        "version": if version.len()<16 && version.split('.').all(|v|v.parse::<u16>().is_ok()){version}else{"other"}
    })
}
struct Event(V, Instant, u64);
impl Drop for Event {
    fn drop(&mut self) {
        self.0["bytes"] = json!(self.2);
        self.0["latency_ms"] = json!(self.1.elapsed().as_millis());
        eprintln!("{}", self.0)
    }
}
fn guid(raw: &str) -> String {
    if matches!(raw.len(), 32 | 36)
        && let Ok(uuid) = Uuid::parse_str(raw)
    {
        return uuid.simple().to_string();
    }
    raw.to_owned()
}
fn id_field(name: &str) -> bool {
    matches!(
        name,
        "id" | "ids"
            | "itemid"
            | "itemids"
            | "parentid"
            | "user_id"
            | "userid"
            | "seriesid"
            | "seasonid"
            | "genreids"
            | "genreid"
            | "channelids"
            | "channelid"
            | "mediasourceid"
            | "livestreamid"
            | "playsessionid"
            | "programid"
            | "artistids"
            | "personids"
            | "studioids"
            | "excludeitemids"
    )
}
fn ids(raw: &str) -> String {
    raw.split(',')
        .map(|v| guid(v.trim()))
        .collect::<Vec<_>>()
        .join(",")
}

async fn handle(State(app): State<App>, req: Request) -> Response {
    use futures_util::StreamExt;
    let start = Instant::now();
    let (p, b) = req.into_parts();
    let peer = p
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let Ok(bytes) = axum::body::to_bytes(b, 1024 * 1024).await else {
        return BAD.into_response();
    };
    let mut body: V = serde_json::from_slice(&bytes).unwrap_or_default();
    // Only normalize DTO identifiers, never opaque credentials or nested WebAuthn data.
    if let Some(fields) = body.as_object_mut() {
        for (k, v) in fields {
            if id_field(&k.to_ascii_lowercase()) {
                match v {
                    V::String(s) => *s = ids(s),
                    V::Array(list) => {
                        for value in list {
                            if let V::String(s) = value {
                                *s = guid(s)
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let r = Call {
        fields: browser_fields(&p.headers),
        method: p.method.to_string(),
        path: p
            .uri
            .path()
            .trim_end_matches('/')
            .split('/')
            .map(guid)
            .collect::<Vec<_>>()
            .join("/"),
        q: url::form_urlencoded::parse(p.uri.query().unwrap_or("").as_bytes())
            .map(|(k, v)| {
                let k = k.to_ascii_lowercase();
                let value = if id_field(&k) {
                    ids(&v)
                } else {
                    v.into_owned()
                };
                (k, value)
            })
            .collect(),
        body,
        ip: client_ip(peer, &p.headers),
        sess: session_cookie_name(&app.cfg.origin),
        h: p.headers,
    };
    let mut event = Event(telemetry(&r), start, 0);
    let res = dispatch(&app, &r)
        .await
        .unwrap_or_else(IntoResponse::into_response);
    let (mut parts, body) = res.into_parts();
    event.0["status"] = json!(parts.status.as_u16());
    if parts.headers.remove("x-incompatible").is_some() {
        event.0["reason"] = json!("NoCompatibleStream")
    }
    // A route may allow caching. Everything else is never stored.
    parts
        .headers
        .entry("cache-control")
        .or_insert_with(|| "private, no-store".parse().unwrap());
    for (name, v) in [
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        (
            "content-security-policy",
            "default-src 'self'; worker-src 'self' blob:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ),
    ] {
        parts.headers.insert(name, v.parse().unwrap());
    }
    if r.method == "HEAD" {
        return Response::from_parts(parts, Body::empty());
    }
    Response::from_parts(
        parts,
        Body::from_stream(
            body.into_data_stream()
                .inspect(move |chunk| event.add(chunk)),
        ),
    )
}
impl Event {
    fn add(&mut self, b: &std::result::Result<Bytes, axum::Error>) {
        if let Ok(b) = b {
            self.2 += b.len() as u64
        }
    }
}
async fn dispatch(a: &App, r: &Call) -> Result {
    let path = r
        .path
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    let p = path.as_slice();
    let method = r.method.as_str();
    if r.h
        .get_all("origin")
        .iter()
        .any(|v| v.to_str().ok() != Some(a.cfg.origin.as_str()))
    {
        return Err(DENY);
    }
    if method == "GET" {
        let path = if r.path.is_empty() {
            "index.html"
        } else {
            r.path.trim_start_matches('/')
        };
        if path == "index.html" {
            let html = include_str!("../web/index.html")
                .replace(
                    "{{hls}}",
                    if a.live_enabled() {
                        r#"<script defer src="/hls.js"></script>"#
                    } else {
                        ""
                    },
                )
                .replace("{{live}}", if a.live_enabled() { "" } else { "hidden" })
                .replace("{{oidc}}", if a.oidc_enabled() { "" } else { "hidden" });
            return Ok(axum::response::Html(html).into_response());
        }
        if !a.live_enabled() && matches!(path, "live.js" | "hls.js") {
            return Err(MISS);
        }
        if let Some(res) = asset(r, path, path) {
            return Ok(res);
        }
    }
    match (method, p) {
        ("GET", ["health"]) => {
            return ok(json!({"healthy":true,"scanning":a.refresh.try_lock().is_err()}));
        }
        ("GET", ["System", "Info", "Public"]) => {
            let mut v = info();
            // The API key can mint a first browser session only from this host.
            v["BootstrapAvailable"] = json!(
                !r.public()
                    && r.ip.is_loopback()
                    && a.db
                        .lock()
                        .unwrap()
                        .users
                        .get(ADMIN)
                        .is_some_and(|u| !u.has_passkey())
            );
            v["SetupCodeActive"] = json!(a.db.lock().unwrap().setup_active());
            v["NativePasskeyApple"] = json!(!a.cfg.apple_app_ids.is_empty());
            v["NativePasskeyAndroid"] = json!(!a.cfg.android_apps.is_empty());
            return ok(v);
        }
        ("GET" | "POST", ["System", "Ping"]) => {
            return ok(json!("Jellyfin Server"));
        }
        ("GET", ["Branding", "Configuration"]) => {
            return ok(json!({
                "LoginDisclaimer": null,
                "CustomCss": null,
                "SplashscreenEnabled": false
            }));
        }
        ("GET", [".well-known", "apple-app-site-association"]) => {
            if a.cfg.apple_app_ids.is_empty() {
                return Err(MISS);
            }
            return ok(json!({
                "webcredentials": { "apps": a.cfg.apple_app_ids }
            }));
        }
        ("GET", [".well-known", "assetlinks.json"]) => {
            if a.cfg.android_apps.is_empty() {
                return Err(MISS);
            }
            let links: Vec<V> = a
                .cfg
                .android_apps
                .iter()
                .map(|app| {
                    json!({
                        "relation": [
                            "delegate_permission/common.handle_all_urls",
                            "delegate_permission/common.get_login_creds"
                        ],
                        "target": {
                            "namespace": "android_app",
                            "package_name": app.package_name,
                            "sha256_cert_fingerprints": app.sha256_cert_fingerprints
                        }
                    })
                })
                .collect();
            return ok(V::Array(links));
        }
        ("GET", ["favicon.ico"]) => return asset(r, "favicon.ico", "favicon-32.png").ok_or(MISS),
        ("GET", ["robots.txt"]) => {
            return Ok((
                [("content-type", "text/plain; charset=utf-8")],
                "User-agent: *\nDisallow: /\n",
            )
                .into_response());
        }
        _ => {}
    }
    if !a.live_enabled()
        && matches!(
            p,
            ["LiveTv" | "LiveStreams", ..]
                | ["DisplayPreferences", "livetv"]
                | ["Videos", "ActiveEncodings"]
        )
    {
        return Err(MISS);
    }
    let (uid, touched) = {
        let mut db = a.db.lock().unwrap();
        let uid = db.identify(a, r);
        (uid, db.has_pending_touch())
    };
    let playback_mutation = matches!(method, "POST" | "DELETE")
        && matches!(
            p,
            ["Sessions", "Playing", ..]
                | [
                    "PlayedItems" | "FavoriteItems" | "UserFavoriteItems" | "UserPlayedItems",
                    _
                ]
                | ["Users", _, "PlayedItems" | "FavoriteItems", _]
        );
    // Persist the hourly web session refresh. Playback mutations persist it inside
    // their own serialized write so they never yield ahead of a later Stopped report.
    if touched && !playback_mutation {
        let _ = auth::flush_touched_async(a).await;
    }
    if let Some(res) = auth::route(a, r, p, uid.as_deref()).await {
        return res;
    }
    #[cfg(feature = "live-tv")]
    if uid.is_none()
        && matches!(method, "GET" | "HEAD")
        && r.token().is_empty()
        && !r.get("livestreamid").is_empty()
    {
        return a.live.native_hls(a, r, p);
    }
    // Native image loaders send no token. The current image tag is the capability.
    if uid.is_none()
        && matches!(method, "GET" | "HEAD")
        && let ["Items", k, "Images", label] | ["Items", k, "Images", label, _] = p
    {
        #[cfg(feature = "live-tv")]
        if a.live_enabled() && live::handles(a, p) {
            return match *label {
                "Primary" => live::logo(a, r, k, true).await,
                _ => Err(NO),
            };
        }
        return library::tagged_image(a, r, k, label).await;
    }
    let uid = uid.ok_or(NO)?;
    let sent = [
        r.get("userid"),
        match p {
            ["Users", user, ..] => user,
            _ => "",
        },
    ];
    if sent
        .iter()
        .any(|k| !k.is_empty() && !a.db.lock().unwrap().own_id(r, &uid, k))
    {
        return Err(DENY);
    }
    match (method, p) {
        ("GET", ["System", "Info"]) => {
            let mut v = info();
            v["HasPendingRestart"] = json!(false);
            v["IsShuttingDown"] = json!(false);
            v["SupportsLibraryMonitor"] = json!(false);
            v["WebSocketPortNumber"] = json!(8096);
            ok(v)
        }
        ("GET", ["Users", _]) => ok(a
            .db
            .lock()
            .unwrap()
            .users
            .get(&uid)
            .ok_or(NO)?
            .public(a, &uid)),
        ("GET", ["Sessions"]) => {
            a.admin(r, &uid)?;
            ok(V::Array(a.db.lock().unwrap().sessions(a)))
        }
        (
            "POST",
            ["Library", "Refresh"] | ["Library", "Media", "Updated"] | ["Items", _, "Refresh"],
        ) => {
            a.admin(r, &uid)?;
            a.rescan().await?;
            empty()
        }
        #[cfg(feature = "live-tv")]
        ("POST", ["Sessions", "Playing", ..])
            if r.item_id().is_some_and(|k| live::handles(a, &["Items", k])) =>
        {
            a.live_access(&uid)?;
            empty()
        }
        #[cfg(feature = "live-tv")]
        _ if live::handles(a, p) => {
            a.live_access(&uid)?;
            live::route(a, r, p, &uid).await
        }
        _ => library::route(a, r, p, &uid).await,
    }
}
static WEB: include_dir::Dir<'static> = include_dir::include_dir!("$OUT_DIR/web");
// Strong validators, one per embedded file, hashed once.
static TAGS: std::sync::LazyLock<Map<&'static str, String>> = std::sync::LazyLock::new(|| {
    WEB.files()
        .filter_map(|f| {
            Some((
                f.path().to_str()?,
                format!("\"{}\"", &hash_bytes(f.contents())[..16]),
            ))
        })
        .collect()
});
// RFC 9110 section 13.1.2: If-None-Match uses weak comparison, so `W/` matches too.
fn not_modified(header: &str, tag: &str) -> bool {
    header
        .split(',')
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == tag)
}
// Serve embedded file `file` as `name` with its ETag. Scripts, styles and the
// manifest have unversioned URLs and module exports that must match the page,
// so browsers revalidate them on every load; a match costs a 304 and no body.
// Images may be reused for a day.
fn asset(r: &Call, name: &str, file: &str) -> Option<Response> {
    let body = WEB.get_file(file)?.contents();
    let tag = TAGS.get(file)?.as_str();
    let cache = if [".png", ".svg", ".ico"].iter().any(|x| name.ends_with(x)) {
        "public, max-age=86400"
    } else {
        "public, no-cache"
    };
    let validators = [("etag", tag), ("cache-control", cache)];
    if not_modified(r.header("if-none-match"), tag) {
        return Some((Code::NOT_MODIFIED, validators).into_response());
    }
    let mime = mime_guess::from_path(file).first_or_octet_stream();
    Some(([("content-type", mime.as_ref())], validators, body).into_response())
}
fn display_preferences(id: &str, client: &str) -> V {
    let mut v = json!({
        "Id": id,
        "RememberIndexing": false,
        "PrimaryImageHeight": 250,
        "PrimaryImageWidth": 250,
        "CustomPrefs": {},
        "ScrollDirection": "Horizontal",
        "ShowBackdrop": true,
        "RememberSorting": false,
        "SortOrder": "Ascending",
        "ShowSidebar": false
    });
    if !client.is_empty() {
        v["Client"] = json!(client);
    }
    v
}
fn info() -> V {
    json!({
        "ServerName": "Corrosion",
        "Version": "10.11.0",
        "ProductName": "Jellyfin Server",
        "Id": &hash("corrosion")[..32],
        "StartupWizardCompleted": true
    })
}
#[cfg(test)]
mod tests;
