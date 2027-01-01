use super::*;
#[cfg(feature = "oidc")]
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, IssuerUrl, Nonce, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
};
use std::collections::VecDeque;
use webauthn_rs::prelude::*;
#[cfg(feature = "oidc")]
#[derive(Deserialize)]
pub struct Oidc {
    issuer: String,
    client_id: String,
    client_secret: Option<String>,
    subjects: Map<String, String>,
}
#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct WatchState {
    #[serde(rename = "Played")]
    pub played: bool,
    #[serde(rename = "PlaybackPositionTicks")]
    pub position_ticks: u64,
    #[serde(rename = "IsFavorite")]
    pub is_favorite: bool,
    #[serde(rename = "LastPlayedDate", skip_serializing_if = "Option::is_none")]
    pub last_played: Option<Arc<str>>,
    #[serde(flatten, default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, V>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct User {
    pub name: String,
    pub cap: Option<u32>,
    keys: Vec<Passkey>,
    pub watch: Map<String, WatchState>,
    // Set by import for Jellyfin users without full Live TV or library access.
    #[serde(default)]
    pub deny_live_tv: bool,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub manager: bool,
    #[serde(default)]
    pub live_blocked: bool,
}
impl User {
    pub fn named(s: &str) -> Self {
        Self {
            name: s.into(),
            ..Default::default()
        }
    }
    pub fn is_admin(&self, k: &str) -> bool {
        k == ADMIN || self.admin
    }
    pub fn has_passkey(&self) -> bool {
        !self.keys.is_empty()
    }
    pub fn live_access(&self) -> bool {
        self.cap.is_none() && !self.deny_live_tv && !self.live_blocked
    }
    pub fn public(&self, a: &App, k: &str) -> V {
        let configuration = json!({
            "PlayDefaultAudioTrack": true,
            "SubtitleMode": "Default",
            "DisplayMissingEpisodes": false,
            "DisplayCollectionsView": false,
            "EnableLocalPassword": false,
            "HidePlayedInLatest": true,
            "RememberAudioSelections": true,
            "RememberSubtitleSelections": true,
            "EnableNextEpisodeAutoPlay": true,
            "OrderedViews": [],
            "MyMediaExcludes": [],
            "GroupedFolders": [],
            "LatestItemsExcludes": []
        });
        let policy = json!({
            "IsAdministrator": self.is_admin(k),
            "IsUserManager": self.manager && !self.is_admin(k),
            "LiveOnly": a.cfg.live_only(),
            "LiveTvBlocked": self.live_blocked,
            "IsDisabled": false,
            "IsHidden": false,
            "EnableUserPreferenceAccess": true,
            "EnableRemoteControlOfOtherUsers": false,
            "EnableSharedDeviceControl": false,
            "EnableRemoteAccess": true,
            "EnableLiveTvManagement": false,
            "EnableLiveTvAccess": a.live_enabled() && self.live_access(),
            "EnableMediaPlayback": true,
            "EnableAudioPlaybackTranscoding": false,
            "EnableVideoPlaybackTranscoding": false,
            "EnablePlaybackRemuxing": false,
            "ForceRemoteSourceTranscoding": false,
            "EnableContentDeletion": false,
            "EnableContentDownloading": false,
            "EnableSyncTranscoding": false,
            "EnableMediaConversion": false,
            "EnableAllFolders": true,
            "EnableAllDevices": true,
            "EnableAllChannels": true,
            "EnabledFolders": [],
            "EnabledDevices": [],
            "EnabledChannels": [],
            "BlockedTags": [],
            "InvalidLoginAttemptCount": 0,
            "LoginAttemptsBeforeLockout": -1,
            "MaxActiveSessions": 0,
            "EnablePublicSharing": false,
            "RemoteClientBitrateLimit": 0,
            "AuthenticationProviderId": "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider",
            "PasswordResetProviderId": "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider",
            "SyncPlayAccess": "None",
            "MaxParentalRatingScore": self.cap
        });
        json!({
            "Id": k,
            "Name": self.name,
            "ServerId": info()["Id"],
            "HasPassword": true,
            "HasConfiguredPassword": true,
            "HasConfiguredEasyPassword": false,
            "Configuration": configuration,
            "Policy": policy
        })
    }
}
mod devices;
mod invites;
mod setup;
#[cfg(feature = "jellyfin-import")]
pub use devices::JellyfinHash;
use devices::{Client, Device, Kind};
pub use setup::SetupCode;

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Db {
    pub users: Map<String, User>,
    devices: Map<String, Device>,
    #[serde(skip)]
    api: Option<Device>,
    pub imported: bool,
    // Signed-in Jellyfin apps were imported. A repeat would restore revoked sessions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub devices_imported: bool,
    // Admin override of the configured tuner slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuner_slots: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_code: Option<SetupCode>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub invites: Map<String, invites::Invite>,
    // Per-installation secret keying artwork capability tags.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag_key: String,
    // Web session refresh generation and last persisted generation.
    #[serde(skip)]
    pub touched: u64,
    #[serde(skip)]
    persisted_touched: u64,
    // Buffered watch progress waits to be written.
    #[serde(skip)]
    dirty: bool,
}
impl Db {
    pub fn has_pending_touch(&self) -> bool {
        self.touched != self.persisted_touched
    }
    pub fn load(path: &PathBuf) -> Self {
        match fs::read(path) {
            Ok(data) => {
                let mut db: Self = serde_json::from_slice(&data).expect("invalid state");
                if let Some(user) = db.users.remove("admin") {
                    db.users.insert(ADMIN.into(), user);
                    for device in db.devices.values_mut().filter(|d| d.uid == "admin") {
                        device.uid = ADMIN.into()
                    }
                    for invite in db.invites.values_mut().filter(|i| i.uid == "admin") {
                        invite.uid = ADMIN.into()
                    }
                }
                // Older sessions have no reliable link to their issuing credential.
                let now = chrono::Utc::now();
                db.devices
                    .retain(|_, d| d.has_provenance() && !d.expired(now));
                db.invites
                    .retain(|_, i| i.expires > now && db.users.contains_key(&i.uid));
                if db.tag_key.is_empty() {
                    db.tag_key = id() + &id();
                    db.dirty = true;
                }
                db
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut db = Self {
                    tag_key: id() + &id(),
                    ..Default::default()
                };
                db.users.insert(ADMIN.into(), User::named("admin"));
                db
            }
            Err(_) => panic!("cannot read state"),
        }
    }
    // A user ID in a request must be the session's own, or the Jellyfin ID imported with it.
    pub fn own_id(&self, r: &Call, uid: &str, sent: &str) -> bool {
        sent == uid
            || (uid == ADMIN && sent == "admin")
            || self
                .devices
                .get(&hash(r.token()))
                .is_some_and(|d| d.uid == uid && d.jellyfin_uid.as_deref() == Some(sent))
    }
    pub fn is_admin(&self, uid: &str) -> bool {
        uid == ADMIN || self.users.get(uid).is_some_and(|u| u.admin)
    }
    // Admin privileges require a passkey, OIDC, or loopback API-key session — never an app password or Quick Connect.
    pub fn admin_session(&self, a: &Server, r: &Call, uid: &str) -> bool {
        self.is_admin(uid) && self.trusted_session(a, r)
    }
    fn manage_users(&self, a: &Server, r: &Call, uid: &str) -> bool {
        (self.is_admin(uid) || self.users.get(uid).is_some_and(|u| u.manager))
            && self.trusted_session(a, r)
    }
    fn check_target(&self, a: &Server, r: &Call, caller: &str, k: &str) -> Result<()> {
        if self.admin_session(a, r, caller)
            || (self.manage_users(a, r, caller)
                && !self.is_admin(k)
                && !self.users.get(k).is_some_and(|u| u.manager))
        {
            Ok(())
        } else {
            Err(DENY)
        }
    }
    fn trusted_session(&self, a: &Server, r: &Call) -> bool {
        let owner = hash(r.token());
        if owner == a.api_key_hash {
            return true;
        }
        self.devices.get(&owner).is_some_and(|d| {
            matches!(
                d.kind,
                Kind::PasskeyWeb | Kind::PasskeyNative | Kind::OidcWeb | Kind::ApiKey
            )
        })
    }
    fn add_key(&mut self, uid: &str, key: Passkey) -> Result<()> {
        if self
            .users
            .values()
            .flat_map(|u| &u.keys)
            .any(|x| x.cred_id() == key.cred_id())
        {
            return Err(DENY);
        }
        self.users.get_mut(uid).ok_or(NO)?.keys.push(key);
        // Any admin passkey ends first-boot setup for good.
        if uid == ADMIN {
            self.setup_code = None;
        }
        Ok(())
    }
}
pub(crate) enum SessionAction {
    None,
    Insert {
        owner: String,
        uid: String,
        session: V,
        item_key: String,
    },
    Remove(String),
}
fn session_owner_valid(db: &Db, api: &str, owner: &str) -> bool {
    owner == api
        || db
            .devices
            .get(owner)
            .is_some_and(|d| !d.app && db.users.contains_key(&d.uid))
}
fn apply_session_action(a: &App, db: &Db, action: SessionAction, state: Option<&WatchState>) {
    match action {
        SessionAction::None => {}
        SessionAction::Remove(owner) => {
            a.sessions.lock().unwrap().remove(&owner);
        }
        SessionAction::Insert {
            owner,
            uid,
            session,
            item_key,
        } => {
            if let Some(state) = state
                && session_owner_valid(db, a.api_key_hash.as_str(), &owner)
            {
                a.sessions.lock().unwrap().insert(
                    owner,
                    PlaybackSession {
                        updated: Instant::now(),
                        uid,
                        session,
                        item_key,
                        state: state.clone(),
                    },
                );
            }
        }
    }
}
pub fn change<T>(a: &App, f: impl FnOnce(&mut Db) -> Result<T>) -> Result<T> {
    commit_inner(a, f, SessionAction::None, |_| None)
}
pub async fn flush_touched_async(a: &App) -> Result<()> {
    let queue_guard = a.auth.write_queue.clone().lock_owned().await;
    if a.auth.closing.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(ERR);
    }
    if !a.db.lock().unwrap().has_pending_touch() {
        return Ok(());
    }
    let app = a.clone();
    tokio::task::spawn_blocking(move || {
        let _queue_guard = queue_guard;
        commit_inner(&app, |_| Ok(()), SessionAction::None, |_| None)
    })
    .await
    .map_err(|_| ERR)?
}
// Players report progress every few seconds. Keep it in memory and write it at
// most every 30 seconds. Any other change writes it too. All reports are
// serialized in submission order and publish session updates inside the lock.
pub(crate) async fn report_playback(
    a: &App,
    force_persist: bool,
    f: impl FnOnce(&mut Db) -> Result<WatchState> + Send + 'static,
    session: SessionAction,
) -> Result<WatchState> {
    let queue_guard = a.auth.write_queue.clone().lock_owned().await;
    if a.auth.closing.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(ERR);
    }
    let due = force_persist
        || a.db.lock().unwrap().has_pending_touch()
        || a.auth
            .flushed
            .lock()
            .unwrap()
            .is_none_or(|t| t.elapsed().as_secs() >= 30);
    if !due {
        if let Ok(_write_guard) = a.auth.write_lock.try_lock() {
            let mut guard = a.db.lock().unwrap();
            let state = f(&mut guard)?;
            guard.dirty = true;
            apply_session_action(a, &guard, session, Some(&state));
            return Ok(state);
        }
        let app = a.clone();
        return tokio::task::spawn_blocking(move || {
            let _queue_guard = queue_guard;
            let _write_guard = app.auth.write_lock.lock().unwrap();
            let mut guard = app.db.lock().unwrap();
            let state = f(&mut guard)?;
            guard.dirty = true;
            apply_session_action(&app, &guard, session, Some(&state));
            Ok(state)
        })
        .await
        .map_err(|_| ERR)?;
    }
    let app = a.clone();
    tokio::task::spawn_blocking(move || {
        let _queue_guard = queue_guard;
        commit_inner(&app, f, session, |s| Some(s))
    })
    .await
    .map_err(|_| ERR)?
}
// Stop admitting async state writes, drain accepted writes, and flush dirty state.
pub async fn shutdown_flush(a: &App) -> Result<()> {
    a.auth
        .closing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let queue_guard = a.auth.write_queue.clone().lock_owned().await;
    let app = a.clone();
    tokio::task::spawn_blocking(move || {
        let _queue_guard = queue_guard;
        flush(&app)
    })
    .await
    .map_err(|_| ERR)?
}
fn write_state(path: &std::path::Path, db: &Db) -> Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let tmp = path.with_extension(id());
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|_| ERR)?;
    let bytes = serde_json::to_vec(db).map_err(|_| ERR)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|_| {
            let _ = fs::remove_file(&tmp);
            ERR
        })
}
pub fn flush(a: &App) -> Result<()> {
    let _write_guard = a.auth.write_lock.lock().unwrap();
    let (db, snapshot_touched) = {
        let guard = a.db.lock().unwrap();
        if !guard.dirty && !guard.has_pending_touch() {
            return Ok(());
        }
        (guard.clone(), guard.touched)
    };
    write_state(&a.cfg.state, &db)?;
    let mut guard = a.db.lock().unwrap();
    guard.dirty = false;
    guard.persisted_touched = snapshot_touched;
    *a.auth.flushed.lock().unwrap() = Some(Instant::now());
    Ok(())
}
fn commit_inner<T>(
    a: &App,
    f: impl FnOnce(&mut Db) -> Result<T>,
    session: SessionAction,
    watch_state: impl FnOnce(&T) -> Option<&WatchState>,
) -> Result<T> {
    let _write_guard = a.auth.write_lock.lock().unwrap();
    let (mut db, snapshot_touched) = {
        let guard = a.db.lock().unwrap();
        (guard.clone(), guard.touched)
    };
    let res = f(&mut db)?;
    write_state(&a.cfg.state, &db)?;
    db.dirty = false;
    db.persisted_touched = snapshot_touched;
    let mut guard = a.db.lock().unwrap();
    // Preserve concurrent identify() metadata updates that ran while a.db was unlocked.
    if let Some(ref cur_api) = guard.api {
        let keep = db
            .api
            .as_ref()
            .is_none_or(|d| cur_api.last_used_at > d.last_used_at);
        if keep {
            db.api = Some(cur_api.clone());
        }
    }
    for (k, cur_d) in &guard.devices {
        if let Some(next_d) = db.devices.get_mut(k)
            && cur_d.last_used_at > next_d.last_used_at
        {
            next_d.last_used_at = cur_d.last_used_at;
        }
    }
    db.touched = guard.touched;
    if guard.devices.len() > db.devices.len() || guard.users.len() > db.users.len() {
        let api = a.api_key_hash.as_str();
        let valid = |owner: &str| session_owner_valid(&db, api, owner);
        #[cfg(feature = "live-tv")]
        a.live.retain_sessions(valid);
        a.sessions.lock().unwrap().retain(|owner, _| valid(owner));
    }
    #[cfg(feature = "live-tv")]
    if guard
        .users
        .iter()
        .any(|(k, u)| u.live_access() && db.users.get(k).is_some_and(|v| !v.live_access()))
    {
        a.live
            .retain_users(|k| db.users.get(k).is_some_and(User::live_access));
    }
    apply_session_action(a, &db, session, watch_state(&res));
    *guard = db;
    *a.auth.flushed.lock().unwrap() = Some(Instant::now());
    Ok(res)
}
const CLIENTS: usize = 4096;
// One-minute sliding window per client address. A full table drops the client
// idle longest, which only resets that client's own limit.
#[derive(Default)]
pub(crate) struct Limiter(Mutex<Map<IpAddr, VecDeque<Instant>>>);
impl Limiter {
    pub(crate) fn hit(&self, ip: IpAddr, max: usize) -> Result<()> {
        let ip = prefix(ip);
        let mut m = self.0.lock().unwrap();
        m.retain(|_, q| {
            while q.front().is_some_and(|t| t.elapsed().as_secs() >= 60) {
                q.pop_front();
            }
            !q.is_empty()
        });
        if m.len() >= CLIENTS
            && !m.contains_key(&ip)
            && let Some(idle) = m
                .iter()
                .min_by_key(|(_, q)| q.back().copied())
                .map(|(k, _)| *k)
        {
            m.remove(&idle);
        }
        let q = m.entry(ip).or_default();
        if q.len() >= max {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        q.push_back(Instant::now());
        Ok(())
    }
}
// Limit IPv6 clients by /64, the smallest block one subscriber usually holds.
fn prefix(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !u128::from(u64::MAX)).into()),
        v4 => v4,
    }
}
// Each client holds at most PENDING codes, so it cannot evict another client's code.
const PENDING: usize = 8;
struct Pairing {
    client: Client,
    device_id: String,
    ip: IpAddr,
    added: chrono::DateTime<chrono::Utc>,
    expires: chrono::DateTime<chrono::Utc>,
    created: Instant,
    code: String,
    user: Option<String>,
}
impl Pairing {
    fn result(&self, secret: &str) -> V {
        json!({
            "Authenticated": self.user.is_some(),
            "Secret": secret,
            "Code": self.code,
            "DeviceId": self.device_id,
            "DeviceName": self.client.device_name,
            "AppName": self.client.app_name,
            "AppVersion": self.client.version,
            "DateAdded": self.added.to_rfc3339()
        })
    }
}
#[derive(Default)]
struct QuickConnect {
    pending: Map<String, Pairing>,
    previews: Map<String, (Instant, u8)>,
    failures: Map<String, (Instant, u8)>,
}
impl QuickConnect {
    fn purge(&mut self) {
        self.pending
            .retain(|_, p| p.created.elapsed().as_secs() < 300);
        self.previews.retain(|_, (t, _)| t.elapsed().as_secs() < 60);
        self.failures.retain(|_, (t, _)| t.elapsed().as_secs() < 60);
    }
    fn initiate(&mut self, r: &Call) -> Result {
        self.purge();
        let ip = prefix(r.ip);
        let own = self.pending.values().filter(|p| p.ip == ip).count();
        if own >= PENDING || self.pending.len() >= 256 {
            let oldest = self
                .pending
                .iter()
                .filter(|(_, p)| own < PENDING || p.ip == ip)
                .min_by_key(|(_, v)| v.created)
                .unwrap()
                .0
                .clone();
            self.pending.remove(&oldest);
        }
        let code = loop {
            let c = format!("{:06}", Uuid::new_v4().as_u128() % 1000000);
            if !self.pending.values().any(|p| p.code == c) {
                break c;
            }
        };
        let secret = id();
        let now = chrono::Utc::now();
        let device_id = match r.field("DeviceId") {
            "" => secret.clone(),
            id => id.to_owned(),
        };
        let pairing = Pairing {
            client: Client::native(r).defaults("Jellyfin", "TV"),
            device_id,
            ip,
            added: now,
            expires: now + chrono::Duration::minutes(5),
            created: Instant::now(),
            code,
            user: None,
        };
        let reply = pairing.result(&secret);
        self.pending.insert(secret, pairing);
        ok(reply)
    }
    fn preview(&mut self, caller: &str, code: &str) -> Result {
        self.purge();
        let count = &mut self
            .previews
            .entry(caller.into())
            .or_insert((Instant::now(), 0))
            .1;
        if *count >= 10 {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        *count += 1;
        let p = self
            .pending
            .values()
            .find(|p| p.code == code && p.user.is_none())
            .ok_or(MISS)?;
        ok(p.client.preview(code, p.expires))
    }
    fn approve(&mut self, r: &Call, caller: &str, user: &str) -> Result {
        self.purge();
        let code = r.body["code"]
            .as_str()
            .or(r.body["Code"].as_str())
            .unwrap_or_else(|| r.get("code"));
        if self.failures.get(caller).is_some_and(|(_, n)| *n >= 10) {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        if let Some(p) = self
            .pending
            .values_mut()
            .find(|p| p.code == code && p.user.is_none())
        {
            p.user = Some(user.into());
            return ok(json!(true));
        }
        self.failures
            .entry(caller.into())
            .or_insert((Instant::now(), 0))
            .1 += 1;
        Err(MISS)
    }
}
enum Flow {
    Register(String, PasskeyRegistration),
    Login(String, PasskeyAuthentication),
    DiscoverableLogin(DiscoverableAuthentication),
    // Bound to the code digest at start. A new code ends the ceremony.
    Setup(String, PasskeyRegistration),
}
const CHALLENGE_LIMIT: usize = 1024;
struct Challenges<T>(Mutex<VecDeque<(Instant, String, T)>>);
impl<T> Default for Challenges<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}
impl<T> Challenges<T> {
    fn pending(&self) -> std::sync::MutexGuard<'_, VecDeque<(Instant, String, T)>> {
        let mut q = self.0.lock().unwrap();
        while q
            .front()
            .is_some_and(|(t, _, _)| t.elapsed().as_secs() >= 300)
        {
            q.pop_front();
        }
        q
    }
    fn insert(&self, key: String, value: T) {
        let mut q = self.pending();
        if q.len() >= CHALLENGE_LIMIT {
            q.pop_front();
        }
        q.push_back((Instant::now(), key, value));
    }
    fn take(&self, key: &str) -> Result<T> {
        let mut q = self.pending();
        let index = q.iter().position(|(_, k, _)| k == key).ok_or(NO)?;
        Ok(q.remove(index).unwrap().2)
    }
}
pub struct Auth {
    web: Webauthn,
    quick: Mutex<QuickConnect>,
    invites: Mutex<invites::Invites>,
    // Registration and sign-in ceremonies queue apart, so anonymous sign-in
    // floods cannot evict a registration.
    passkeys: Challenges<Flow>,
    logins: Challenges<Flow>,
    #[cfg(feature = "oidc")]
    identities: Challenges<(Nonce, PkceCodeVerifier)>,
    quick_starts: Limiter,
    login_starts: Limiter,
    password_attempts: Limiter,
    pub(crate) hashing: Arc<tokio::sync::Mutex<()>>,
    #[cfg(test)]
    pub(crate) hash_gate: Arc<tokio::sync::Mutex<()>>,
    #[cfg(feature = "oidc")]
    oidc_starts: Limiter,
    #[cfg(feature = "oidc")]
    oidc_callbacks: Limiter,
    #[cfg(feature = "oidc")]
    oidc_http: reqwest::Client,
    flushed: Mutex<Option<Instant>>,
    // Serializes state persistence without holding `Server::db` across disk fsync.
    write_lock: Mutex<()>,
    // FIFO queue ordering async state writes and playback session updates.
    write_queue: Arc<tokio::sync::Mutex<()>>,
    // Set during shutdown to reject new async writes before the final flush.
    closing: std::sync::atomic::AtomicBool,
}
impl Auth {
    pub fn new(origin: &str, extra_origins: &[String]) -> Self {
        let url = Url::parse(origin).expect("origin");
        let mut builder = WebauthnBuilder::new(url.host_str().unwrap(), &url)
            .unwrap()
            .rp_name("Corrosion");
        for extra in extra_origins {
            if let Ok(extra_url) = Url::parse(extra) {
                builder = builder.append_allowed_origin(&extra_url);
            }
        }
        let web = builder.build().unwrap();
        #[cfg(feature = "oidc")]
        let oidc_http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .expect("oidc http client");
        Self {
            web,
            quick: Default::default(),
            invites: Default::default(),
            passkeys: Default::default(),
            logins: Default::default(),
            #[cfg(feature = "oidc")]
            identities: Default::default(),
            quick_starts: Default::default(),
            login_starts: Default::default(),
            password_attempts: Default::default(),
            hashing: Default::default(),
            #[cfg(test)]
            hash_gate: Default::default(),
            #[cfg(feature = "oidc")]
            oidc_starts: Default::default(),
            #[cfg(feature = "oidc")]
            oidc_callbacks: Default::default(),
            #[cfg(feature = "oidc")]
            oidc_http,
            flushed: Default::default(),
            write_lock: Default::default(),
            write_queue: Default::default(),
            closing: Default::default(),
        }
    }
}
const SESSION_IDLE: i64 = 30 * 24 * 3600;
pub(super) fn session_cookie(a: &App, mut res: Response, token: &str) -> Response {
    let secure = if a.cfg.origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let name = session_cookie_name(&a.cfg.origin);
    res.headers_mut().insert(
        "set-cookie",
        format!("{name}={token}; Path=/; HttpOnly{secure}; SameSite=Lax; Max-Age={SESSION_IDLE}")
            .parse()
            .unwrap(),
    );
    res
}
#[cfg(feature = "oidc")]
fn oidc_cookie_header(origin: &str, val: &str, max_age: i64) -> String {
    let secure = if origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let name = oidc_cookie_name(origin);
    format!("{name}={val}; Path=/; HttpOnly{secure}; SameSite=Lax; Max-Age={max_age}")
}
fn target(body: &V) -> Result<Option<&str>> {
    body.get("user_id")
        .or_else(|| body.get("UserId"))
        .map(|v| v.as_str().ok_or(BAD))
        .transpose()
}
impl Auth {
    fn registration(&self, k: &str, u: &User) -> Result<(V, PasskeyRegistration)> {
        let uuid = Uuid::parse_str(&hash(k)[..32]).unwrap();
        let (challenge, state) = self
            .web
            .start_passkey_registration(
                uuid,
                &u.name,
                &u.name,
                Some(u.keys.iter().map(|x| x.cred_id().clone()).collect()),
            )
            .map_err(|_| BAD)?;
        let mut options = serde_json::to_value(challenge).map_err(|_| BAD)?;
        // Prefer discoverable passkeys so native apps can sign in without a username while keeping
        // non-resident security keys working.
        if let Some(sel) = options
            .get_mut("publicKey")
            .and_then(|p| p.get_mut("authenticatorSelection"))
            .and_then(V::as_object_mut)
        {
            sel.insert("residentKey".into(), json!("preferred"));
        }
        Ok((options, state))
    }
    fn verify_registration(&self, body: &V, state: &PasskeyRegistration) -> Result<Passkey> {
        self.web
            .finish_passkey_registration(
                &serde_json::from_value(body["credential"].clone()).map_err(|_| BAD)?,
                state,
            )
            .map_err(|_| NO)
    }
}
// `GET /account` lists at most this many users; the picker searches the rest.
const ACCOUNT_USERS: usize = 25;
// Users matching `q` (lowercase): exact, then prefix, then substring; then by name and id.
fn ranked<'a>(db: &'a Db, q: &str) -> Vec<(&'a str, &'a User)> {
    let mut hits: Vec<_> = db
        .users
        .iter()
        .filter_map(|(k, u)| {
            let name = u.name.to_lowercase();
            let rank = match name.find(q)? {
                _ if name == q => 0,
                0 => 1,
                _ => 2,
            };
            Some((rank, name, k.as_str(), u))
        })
        .collect();
    hits.sort_unstable_by(|a, b| (a.0, &a.1, a.2).cmp(&(b.0, &b.1, b.2)));
    hits.into_iter().map(|(_, _, k, u)| (k, u)).collect()
}
fn web_login(a: &App, uid: &str, r: &Call, kind: Kind) -> Result {
    let token = change(a, |db| db.issue(uid, kind, Client::web(r)))?;
    Ok(session_cookie(a, Code::NO_CONTENT.into_response(), &token))
}
pub async fn route(a: &App, r: &Call, p: &[&str], uid: Option<&str>) -> Option<Result> {
    match p {
        #[cfg(feature = "oidc")]
        ["auth", "oidc"] | ["auth", "oidc", "callback"] if r.method == "GET" => {
            Some(oidc(a, r, p).await)
        }
        ["Users", "AuthenticateByName"] if r.method == "POST" => Some(password_login(a, r).await),
        ["QuickConnect", ..]
        | [
            "Users",
            "Public" | "Me" | "AuthenticateByName" | "AuthenticateWithQuickConnect",
        ]
        | ["account", ..]
        | ["auth", ..] => Some(local(a, r, p, uid)),
        _ => None,
    }
}
async fn password_login(a: &App, r: &Call) -> Result {
    let auth = &a.auth;
    auth.password_attempts.hit(r.ip, 15)?;
    let name = r.body["Username"].as_str().unwrap_or("");
    let pw = r.body["Pw"]
        .as_str()
        .or(r.body["Password"].as_str())
        .ok_or(NO)?;
    let minted = a.db.lock().unwrap().check_password(name, pw);
    let digest = match minted {
        Ok(digest) => digest,
        Err(e) => {
            let found = a.db.lock().unwrap().jellyfin_password(name);
            let (key, stored) = found.ok_or(e)?;
            let pw = pw.to_owned();
            // The hash is slow by design. Run one at a time, off the async threads.
            // Keep the guard inside the blocking task so a dropped request cannot release it early.
            let turn = auth.hashing.clone().lock_owned().await;
            #[cfg(test)]
            let gate = auth.hash_gate.clone();
            tokio::task::spawn_blocking(move || {
                let _turn = turn;
                #[cfg(test)]
                drop(gate.blocking_lock());
                stored.verify(&pw)
            })
            .await
            .map_err(|_| ERR)?
            .then_some(key)
            .ok_or(NO)?
        }
    };
    change(a, |db| db.app_login(a, r, &digest))
}
fn local(a: &App, r: &Call, p: &[&str], uid: Option<&str>) -> Result {
    let auth = &a.auth;
    let b = &r.body;
    let name = b["Username"].as_str().unwrap_or("");
    let lookup = || {
        a.db.lock()
            .unwrap()
            .users
            .iter()
            .find(|(_, u)| u.name.eq_ignore_ascii_case(name))
            .map(|(k, u)| (k.clone(), u.clone()))
            .ok_or(NO)
    };
    let web_access = || {
        let k = uid.ok_or(NO)?;
        if r.token() != r.session_cookie() && hash(r.token()) != hash(&a.cfg.api_key) {
            return Err(DENY);
        }
        Ok(k)
    };
    match (r.method.as_str(), p) {
        (_, ["account", "invites", rest @ ..]) => {
            let caller = web_access()?;
            auth.invites.lock().unwrap().manage(a, r, rest, caller)
        }
        ("POST", ["auth", "invite", action @ ("inspect" | "start" | "finish")]) => {
            let token = b["token"].as_str().ok_or(BAD)?;
            auth.invites.lock().unwrap().redeem(a, r, token, action)
        }
        ("POST", ["auth", "setup-code"]) => {
            if r.public() || !r.ip.is_loopback() {
                return Err(NO);
            }
            a.admin(r, web_access()?)?;
            setup::mint(a)
        }
        ("POST", ["auth", "setup", "start"]) => setup::start(a, r),
        ("POST", ["auth", "setup", "finish"]) => setup::finish(a, r),
        ("GET", ["account", "quickconnect", code]) => {
            auth.quick.lock().unwrap().preview(uid.ok_or(NO)?, code)
        }
        ("GET", ["account", "devices"]) => {
            let k = uid.ok_or(NO)?;
            let db = a.db.lock().unwrap();
            let is_admin = db.admin_session(a, r, k);
            // `all=1` gives an admin the hub's device list without the user list.
            let hub = is_admin && r.get("all") == "1";
            ok(V::Array(db.devices_for(a, k, is_admin, hub)))
        }
        ("GET", ["Users", "Public"]) => ok(json!([])),
        ("GET", ["Users", "Me"]) => {
            let k = uid.ok_or(NO)?;
            ok(a.db.lock().unwrap().users.get(k).ok_or(NO)?.public(a, k))
        }
        ("POST", ["auth", "bootstrap"]) => {
            if r.public() || uid != Some(ADMIN) || hash(r.token()) != hash(&a.cfg.api_key) {
                return Err(NO);
            }
            // Once the admin has a passkey, the API key no longer mints browser sessions.
            if a.db
                .lock()
                .unwrap()
                .users
                .get(ADMIN)
                .is_none_or(|u| !u.keys.is_empty())
            {
                return Err(DENY);
            }
            web_login(a, ADMIN, r, Kind::ApiKey)
        }
        ("GET", ["QuickConnect", "Enabled"]) => ok(json!(true)),
        ("POST", ["QuickConnect", "Initiate"]) => {
            auth.quick_starts.hit(r.ip, 10)?;
            auth.quick.lock().unwrap().initiate(r)
        }
        ("GET", ["QuickConnect", "Connect"]) => {
            let mut qc = auth.quick.lock().unwrap();
            qc.purge();
            let secret = r.get("secret");
            let p = qc.pending.get(secret).ok_or(MISS)?;
            ok(p.result(secret))
        }
        // Approval grants a TV session, so only a browser session may approve.
        ("POST", ["QuickConnect", "Authorize"]) => {
            let caller = web_access()?;
            let user = target(b)?
                .or_else(|| r.q.get("user_id").or(r.q.get("userid")).map(String::as_str))
                .unwrap_or(caller);
            if caller != user {
                a.admin(r, caller)?
            }
            if !a.db.lock().unwrap().users.contains_key(user) {
                return Err(MISS);
            }
            auth.quick.lock().unwrap().approve(r, caller, user)
        }
        ("POST", ["Users", "AuthenticateWithQuickConnect"]) => {
            let (user, client) = {
                let mut qc = auth.quick.lock().unwrap();
                qc.purge();
                let secret = b["Secret"].as_str().ok_or(NO)?;
                let user = qc
                    .pending
                    .get(secret)
                    .and_then(|p| p.user.clone())
                    .ok_or(NO)?;
                (user, qc.pending.remove(secret).unwrap().client)
            };
            change(a, |db| {
                db.native_login(a, r, &user, None, client.exchange(r))
            })
        }
        ("POST", ["auth", "passkey", "register"]) => {
            let k = web_access()?;
            let db = a.db.lock().unwrap();
            let (options, state) = auth.registration(k, db.users.get(k).ok_or(NO)?)?;
            let key = id();
            auth.passkeys
                .insert(key.clone(), Flow::Register(k.into(), state));
            ok(json!({"flow":key,"options":options}))
        }
        ("POST", ["auth", "passkey", "login"]) => {
            auth.login_starts.hit(r.ip, 15)?;
            let key = id();
            if name.is_empty() {
                let (options, state) = auth
                    .web
                    .start_discoverable_authentication()
                    .map_err(|_| NO)?;
                auth.logins
                    .insert(key.clone(), Flow::DiscoverableLogin(state));
                ok(json!({"flow":key,"options":options}))
            } else {
                let (k, u) = lookup()?;
                let (options, state) = auth
                    .web
                    .start_passkey_authentication(&u.keys)
                    .map_err(|_| NO)?;
                auth.logins.insert(key.clone(), Flow::Login(k, state));
                ok(json!({"flow":key,"options":options}))
            }
        }
        ("POST", ["auth", "passkey", "finish"]) => {
            let flow = b["flow"].as_str().ok_or(BAD)?;
            let native = b["native"].as_bool().unwrap_or(false);
            let complete = |k: &str, result: AuthenticationResult| -> Result {
                change(a, |db| {
                    // Another challenge may have completed since this one was issued.
                    let key = db
                        .users
                        .get_mut(k)
                        .ok_or(NO)?
                        .keys
                        .iter_mut()
                        .find(|p| p.cred_id() == result.cred_id())
                        .ok_or(NO)?;
                    let current = Credential::from(key.clone()).counter;
                    if current > 0 && result.counter() <= current {
                        return Err(NO);
                    }
                    key.update_credential(&result);
                    Ok(())
                })?;
                if native {
                    change(a, |db| db.native_passkey_login(a, r, k))
                } else {
                    web_login(a, k, r, Kind::PasskeyWeb)
                }
            };
            match auth
                .passkeys
                .take(flow)
                .or_else(|_| auth.logins.take(flow))?
            {
                Flow::Register(k, state) if Some(k.as_str()) == uid => {
                    web_access()?;
                    let key = auth.verify_registration(b, &state)?;
                    change(a, |db| {
                        db.add_key(&k, key)?;
                        empty()
                    })
                }
                Flow::Login(k, state) => {
                    let result = auth
                        .web
                        .finish_passkey_authentication(
                            &serde_json::from_value(b["credential"].clone()).map_err(|_| BAD)?,
                            &state,
                        )
                        .map_err(|_| NO)?;
                    complete(&k, result)
                }
                Flow::DiscoverableLogin(state) => {
                    let cred: PublicKeyCredential =
                        serde_json::from_value(b["credential"].clone()).map_err(|_| BAD)?;
                    let (user_uuid, cred_id) = auth
                        .web
                        .identify_discoverable_authentication(&cred)
                        .map_err(|_| NO)?;
                    let (k, passkey) = {
                        let db = a.db.lock().unwrap();
                        db.users
                            .iter()
                            .find_map(|(uid, u)| {
                                let expected = Uuid::parse_str(&hash(uid)[..32]).ok()?;
                                if expected != user_uuid {
                                    return None;
                                }
                                let key =
                                    u.keys.iter().find(|p| p.cred_id().as_slice() == cred_id)?;
                                Some((uid.clone(), key.clone()))
                            })
                            .ok_or(NO)?
                    };
                    let result = auth
                        .web
                        .finish_discoverable_authentication_v2(&cred, state, &passkey)
                        .map_err(|_| NO)?;
                    complete(&k, result)
                }
                _ => Err(NO),
            }
        }
        ("GET", ["account"]) => {
            let k = uid.ok_or(NO)?;
            let db = a.db.lock().unwrap();
            let me = db.users.get(k).ok_or(NO)?;
            let is_admin = db.admin_session(a, r, k);
            // The caller always appears; other users fill the rest in name order.
            let (users, total) = if db.manage_users(a, r, k) {
                let mut users: Vec<_> = ranked(&db, "")
                    .into_iter()
                    .filter(|(id, _)| *id != k)
                    .take(ACCOUNT_USERS - 1)
                    .collect();
                users.push((k, me));
                users.sort_by_cached_key(|(id, u)| (u.name.to_lowercase(), *id));
                (users, db.users.len())
            } else {
                (vec![(k, me)], 1)
            };
            let users: Vec<_> = users.iter().map(|(id, u)| u.public(a, id)).collect();
            let devices = db.devices_for(a, k, is_admin, true);
            ok(json!({"User":me.public(a,k),"Users":users,"UsersTotal":total,"Devices":devices}))
        }
        ("GET", ["account", "users"]) => {
            let caller = web_access()?;
            let q = r.get("q").trim();
            let q = q[..q.floor_char_boundary(128)].to_lowercase();
            let limit = r.get("limit").parse().unwrap_or(20usize).clamp(1, 100);
            let offset = r.get("offset").parse().unwrap_or(0usize);
            let db = a.db.lock().unwrap();
            if !db.manage_users(a, r, caller) {
                return Err(DENY);
            }
            let hits = ranked(&db, &q);
            let items: Vec<_> = hits
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(id, u)| u.public(a, id))
                .collect();
            ok(json!({"Total": hits.len(), "Items": items}))
        }
        ("POST", ["account", "users"]) => {
            let caller = web_access()?;
            if name.trim().is_empty() {
                return Err(BAD);
            }
            change(a, |db| {
                let k = db
                    .users
                    .iter()
                    .find(|(_, u)| u.name.eq_ignore_ascii_case(name))
                    .map(|(k, _)| k.clone())
                    .unwrap_or_else(id);
                db.check_target(a, r, caller, &k)?;
                if target(b)?.is_some_and(|uid| uid != k) {
                    return Err(MISS);
                }
                if !db.is_admin(caller)
                    && (b.get("IsAdministrator").is_some() || b.get("IsUserManager").is_some())
                {
                    return Err(DENY);
                }
                let u = db
                    .users
                    .entry(k.clone())
                    .or_insert_with(|| User::named(name));
                if let Some(val) = b.get("EnableLiveTvAccess") {
                    u.live_blocked = !val.as_bool().ok_or(BAD)?;
                }
                if let Some(val) = b.get("IsUserManager") {
                    if u.is_admin(&k) || k == caller {
                        return Err(DENY);
                    }
                    u.manager = val.as_bool().ok_or(BAD)?;
                }
                // Omitted keeps the cap, null clears it, a number sets it.
                if let Some(cap) = b.get("MaxParentalRatingScore") {
                    u.cap = serde_json::from_value(cap.clone()).map_err(|_| BAD)?;
                }
                if let Some(val) = b.get("IsAdministrator") {
                    let grant = val.as_bool().ok_or(BAD)?;
                    if !grant && (k == ADMIN || k == caller) {
                        return Err(DENY);
                    }
                    u.admin = grant;
                    if grant {
                        u.manager = false;
                    }
                }
                ok(u.public(a, &k))
            })
        }
        ("POST", ["account", "users", k, "admin"]) => {
            let caller = web_access()?;
            a.admin(r, caller)?;
            let grant = b["admin"]
                .as_bool()
                .or_else(|| b["IsAdministrator"].as_bool())
                .ok_or(BAD)?;
            if !grant && (*k == ADMIN || *k == caller) {
                return Err(DENY);
            }
            change(a, |db| {
                let u = db.users.get_mut(*k).ok_or(MISS)?;
                u.admin = grant;
                if grant {
                    u.manager = false;
                }
                ok(u.public(a, k))
            })
        }
        // The provider's stream limit changes. Set it without a restart.
        ("POST", ["account", "tuner"]) => {
            a.admin(r, web_access()?)?;
            if !a.live_enabled() {
                return Err(MISS);
            }
            let slots = b["slots"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(BAD)?;
            change(a, |db| {
                db.tuner_slots = Some(slots);
                Ok(())
            })?;
            // Apply the stored value under the lock, so concurrent writes end in order.
            let db = a.db.lock().unwrap();
            #[cfg(feature = "live-tv")]
            a.live.set_slots(db.tuner_slots.unwrap_or(slots));
            ok(json!({"Limit": db.tuner_slots}))
        }
        ("DELETE", ["account", "users", k]) => {
            let caller = web_access()?;
            if *k == ADMIN || *k == caller {
                return Err(DENY);
            }
            change(a, |db| {
                db.check_target(a, r, caller, k)?;
                db.users.remove(*k);
                db.devices.retain(|_, d| d.uid != *k);
                db.invites.retain(|_, i| i.uid != *k);
                empty()
            })
        }
        ("POST", ["account", "passwords"]) => {
            let k = web_access()?;
            let target = target(b)?.unwrap_or(k);
            if k != target {
                a.admin(r, k)?
            }
            let label = b["device_label"]
                .as_str()
                .or(b["Label"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Jellyfin device");
            change(a, |db| {
                db.mint_password(target, &label.chars().take(60).collect::<String>())
            })
        }
        ("DELETE", ["account", "devices", key]) => {
            let k = web_access()?;
            change(a, |db| {
                let is_admin = db.admin_session(a, r, k);
                db.devices.retain(|_, d| {
                    (d.uid != k && !is_admin)
                        || (d.id != *key && d.app_password_id.as_deref() != Some(*key))
                });
                empty()
            })
        }
        ("POST", ["account", "logout"]) => {
            let owner = hash(r.token());
            let res = uid.ok_or(NO).and_then(|user| {
                change(a, |db| {
                    let session = db.devices.get(&owner).ok_or(NO)?;
                    if session.app || session.uid != user {
                        return Err(NO);
                    }
                    db.devices.remove(&owner);
                    empty()
                })
            });
            // Tell the browser to drop the cookie, even when the session is already gone.
            let mut res = res.unwrap_or_else(IntoResponse::into_response);
            let secure = if a.cfg.origin.starts_with("https://") {
                "; Secure"
            } else {
                ""
            };
            res.headers_mut().insert(
                "set-cookie",
                format!(
                    "{}=; Path=/; Max-Age=0; HttpOnly{secure}; SameSite=Lax",
                    r.sess
                )
                .parse()
                .unwrap(),
            );
            Ok(res)
        }
        _ => Err(MISS),
    }
}
#[cfg(feature = "oidc")]
async fn oidc(a: &App, r: &Call, p: &[&str]) -> Result {
    use axum::response::Redirect;
    let cfg = a.cfg.oidc.as_ref().ok_or(MISS)?;
    // Validate limits and callback state before discovery, so invalid or
    // flooded requests cannot drive outbound traffic to the provider.
    let pending = if p == ["auth", "oidc", "callback"] {
        a.auth.oidc_callbacks.hit(r.ip, 60)?;
        let state = r.get("state");
        let cookie_name = oidc_cookie_name(&a.cfg.origin);
        if state.is_empty() || state != r.cookie(cookie_name) {
            return Err(NO);
        }
        Some(a.auth.identities.take(state)?)
    } else if p == ["auth", "oidc"] {
        a.auth.oidc_starts.hit(r.ip, 15)?;
        None
    } else {
        return Err(MISS);
    };
    let http = &a.auth.oidc_http;
    let meta = CoreProviderMetadata::discover_async(
        IssuerUrl::new(cfg.issuer.clone()).map_err(|_| ERR)?,
        http,
    )
    .await
    .map_err(|_| Code::BAD_GATEWAY)?;
    let client = CoreClient::from_provider_metadata(
        meta,
        ClientId::new(cfg.client_id.clone()),
        cfg.client_secret.clone().map(ClientSecret::new),
    )
    .set_redirect_uri(
        RedirectUrl::new(format!("{}/auth/oidc/callback", a.cfg.origin)).map_err(|_| ERR)?,
    );
    let Some((nonce, verifier)) = pending else {
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(challenge)
            .url();
        a.auth
            .identities
            .insert(state.secret().clone(), (nonce, verifier));
        let mut res = Redirect::to(url.as_str()).into_response();
        res.headers_mut().insert(
            "set-cookie",
            oidc_cookie_header(&a.cfg.origin, state.secret(), 300)
                .parse()
                .unwrap(),
        );
        return Ok(res);
    };
    let tokens = client
        .exchange_code(AuthorizationCode::new(r.get("code").into()))
        .map_err(|_| ERR)?
        .set_pkce_verifier(verifier)
        .request_async(http)
        .await
        .map_err(|_| NO)?;
    let claims = tokens
        .id_token()
        .ok_or(NO)?
        .claims(&client.id_token_verifier(), &nonce)
        .map_err(|_| NO)?;
    let user = cfg.subjects.get(claims.subject().as_str()).ok_or(DENY)?;
    let user = if user == "admin" { ADMIN } else { user };
    let token = change(a, |db| db.issue(user, Kind::OidcWeb, Client::web(r)))?;
    let mut res = session_cookie(a, Redirect::to("/").into_response(), &token);
    res.headers_mut().append(
        "set-cookie",
        oidc_cookie_header(&a.cfg.origin, "", 0).parse().unwrap(),
    );
    Ok(res)
}

#[cfg(test)]
impl Auth {
    pub(crate) fn pending_for(&self, ip: IpAddr) -> usize {
        let mut q = self.quick.lock().unwrap();
        q.purge();
        q.pending.values().filter(|p| p.ip == prefix(ip)).count()
    }
}
#[cfg(all(test, feature = "oidc"))]
mod tests {
    use super::*;
    #[test]
    fn challenge_pressure_evicts_only_the_oldest_in_the_same_protocol() {
        let auth = Auth::new("https://example.test", &[]);
        let registration = auth
            .web
            .start_passkey_registration(Uuid::new_v4(), "viewer", "viewer", None)
            .unwrap()
            .1;
        let register = |key: String| {
            auth.passkeys
                .insert(key, Flow::Register(ADMIN.into(), registration.clone()))
        };
        let oidc = |key: String| {
            auth.identities.insert(
                key,
                (
                    Nonce::new_random(),
                    PkceCodeChallenge::new_random_sha256().1,
                ),
            )
        };
        oidc("pending".into());
        for n in 0..=CHALLENGE_LIMIT {
            register(n.to_string());
        }
        assert!(auth.identities.take("pending").is_ok());
        assert!(auth.passkeys.take("0").is_err());
        assert_eq!(auth.passkeys.pending().len(), CHALLENGE_LIMIT);
        for n in 0..=CHALLENGE_LIMIT {
            oidc(n.to_string());
        }
        assert!(auth.passkeys.take("1").is_ok());
        assert_eq!(auth.identities.pending().len(), CHALLENGE_LIMIT);
        assert!(auth.identities.take("0").is_err());
        assert!(auth.identities.take("1").is_ok());
        assert!(auth.identities.take("1").is_err());
        auth.passkeys.pending().front_mut().unwrap().0 -= Duration::from_secs(301);
        assert!(auth.passkeys.take("2").is_err());
        assert!(auth.passkeys.take("3").is_ok());
    }
}
