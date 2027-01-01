use super::*;
use chrono::{DateTime, Utc};
use rand::{RngExt, rand_core::UnwrapErr, rngs::SysRng};
use subtle::ConstantTimeEq;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    PasskeyWeb,
    PasskeyNative,
    OidcWeb,
    QuickConnect,
    AppPassword,
    ApiKey,
    #[default]
    Legacy,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Client {
    pub(super) app_name: String,
    pub(super) device_name: String,
    pub(super) version: String,
}
fn short(s: &str) -> String {
    s.trim().chars().take(80).collect()
}
impl Client {
    pub(super) fn native(r: &Call) -> Self {
        Self {
            app_name: short(r.field("Client")),
            device_name: short(r.field("Device")),
            version: short(r.field("Version")),
        }
    }
    pub(super) fn web(r: &Call) -> Self {
        let ua = r.header("user-agent");
        let browser = [
            ("Edg/", "Edge"),
            ("Firefox/", "Firefox"),
            ("Chrome/", "Chrome"),
            ("Safari/", "Safari"),
        ]
        .into_iter()
        .find(|(part, _)| ua.contains(part))
        .map_or("Web browser", |(_, name)| name);
        let platform = ["iPhone", "iPad", "Android", "Macintosh", "Windows", "Linux"]
            .into_iter()
            .find(|part| ua.contains(part));
        Self {
            app_name: "Corrosion Web".into(),
            device_name: platform.map_or_else(|| browser.into(), |os| format!("{browser} on {os}")),
            version: short(r.field("Version")),
        }
    }
    pub(super) fn defaults(mut self, app: &str, device: &str) -> Self {
        if self.app_name.is_empty() {
            self.app_name = app.into()
        }
        if self.device_name.is_empty() {
            self.device_name = device.into()
        }
        self
    }
    pub(super) fn exchange(self, r: &Call) -> Self {
        let mut client = Self::native(r).defaults(&self.app_name, &self.device_name);
        if client.version.is_empty() {
            client.version = self.version
        }
        client
    }
    pub(super) fn preview(&self, code: &str, expires: DateTime<Utc>) -> V {
        json!({"DeviceName":self.device_name,"AppName":self.app_name,"AppVersion":self.version,"ExpiresAt":expires,"Code":code})
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Device {
    pub(super) uid: String,
    label: String,
    pub(super) app: bool,
    pub(super) id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) app_password_id: Option<String>,
    #[serde(default)]
    pub(super) kind: Kind,
    #[serde(default)]
    client: Client,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub(super) last_used_at: Option<DateTime<Utc>>,
    // A Jellyfin password hash. Its map key is random, so no plain digest can match it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jellyfin_hash: Option<String>,
    // The user ID an app signed in to Jellyfin still sends. It is valid for this session only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) jellyfin_uid: Option<String>,
}

// Jellyfin stores `$PBKDF2-SHA512$iterations=N$SALT$HASH` with hex salt and hash.
pub struct JellyfinHash {
    rounds: u32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}
impl JellyfinHash {
    pub fn parse(s: &str) -> Option<Self> {
        let hex = |s: &str| -> Option<Vec<u8>> {
            s.as_bytes()
                .chunks(2)
                .map(|b| match b {
                    [a, b] => {
                        let digit = |c: &u8| (*c as char).to_digit(16);
                        Some((digit(a)? * 16 + digit(b)?) as u8)
                    }
                    _ => None,
                })
                .collect()
        };
        let mut parts = s.strip_prefix("$PBKDF2-SHA512$iterations=")?.split('$');
        let out = Self {
            rounds: parts.next()?.parse().ok()?,
            salt: hex(parts.next()?)?,
            hash: hex(parts.next()?)?,
        };
        // Bound the work one sign-in can cost and refuse truncated hashes.
        (parts.next().is_none()
            && (1..=1_000_000).contains(&out.rounds)
            && !out.salt.is_empty()
            && (32..=64).contains(&out.hash.len()))
        .then_some(out)
    }
    pub(super) fn verify(&self, pw: &str) -> bool {
        let mut out = vec![0; self.hash.len()];
        pbkdf2::pbkdf2_hmac::<sha2::Sha512>(pw.as_bytes(), &self.salt, self.rounds, &mut out);
        out.ct_eq(&self.hash).into()
    }
}

fn password() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut out = String::with_capacity(11);
    for i in 0..9 {
        if i > 0 && i % 3 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[UnwrapErr(SysRng).random_range(0..ALPHABET.len())] as char);
    }
    out
}

impl Device {
    fn new(uid: &str, id: String, kind: Kind, client: Client) -> Self {
        let now = Utc::now();
        Self {
            uid: uid.into(),
            label: client.device_name.clone(),
            app: false,
            app_password_id: None,
            id,
            kind,
            client,
            created_at: Some(now),
            last_used_at: Some(now),
            jellyfin_hash: None,
            jellyfin_uid: None,
        }
    }
    fn web(&self) -> bool {
        matches!(self.kind, Kind::PasskeyWeb | Kind::OidcWeb | Kind::ApiKey)
    }
    // Browser sessions end after 30 idle days. A session without a timestamp fails closed.
    pub(super) fn expired(&self, now: DateTime<Utc>) -> bool {
        self.web()
            && self
                .last_used_at
                .or(self.created_at)
                .is_none_or(|t| (now - t).num_seconds() >= SESSION_IDLE)
    }
    pub(super) fn has_provenance(&self) -> bool {
        self.app
            || match self.kind {
                Kind::Legacy => false,
                Kind::AppPassword => self.app_password_id.is_some(),
                _ => true,
            }
    }
    fn metadata(&self, user: &User, title: &V, connected: bool) -> V {
        let kind = if self.app {
            Kind::AppPassword
        } else {
            self.kind
        };
        json!({
            "id":self.id, "user_id":self.uid, "username":user.name, "kind":kind,
            "app_name":self.client.app_name, "device_name":self.client.device_name,
            "device_label":self.label, "created_at":self.created_at,
            "last_used_at":self.last_used_at, "last_active_at":self.last_used_at,
            "connected":connected, "ever_connected":self.last_used_at.is_some(),
            "app_password_id":self.app_password_id, "now_playing":title
        })
    }
    fn enrich(&self, session: &mut V, user: &User) {
        let title = &session["NowPlayingItem"]["Name"];
        let meta = self.metadata(user, title, true);
        session["Client"] = json!(self.client.app_name);
        session["DeviceName"] = json!(self.client.device_name);
        session["ApplicationVersion"] = json!(self.client.version);
        session["UserName"] = json!(user.name);
        if let Some(last) = self.last_used_at {
            session["LastActivityDate"] = json!(last);
            session["LastPlaybackCheckIn"] = json!(last);
        }
        session
            .as_object_mut()
            .unwrap()
            .extend(meta.as_object().unwrap().clone());
    }
}
impl Db {
    pub fn session_user(&self, a: &App, owner: &str) -> Option<&str> {
        if owner == a.api_key_hash {
            Some(ADMIN)
        } else {
            self.devices
                .get(owner)
                .filter(|d| !d.app && self.users.contains_key(&d.uid))
                .filter(|d| !d.expired(Utc::now()))
                .filter(|d| d.kind != Kind::OidcWeb || a.oidc_enabled())
                .map(|d| d.uid.as_str())
        }
    }
    pub fn identify(&mut self, a: &App, r: &Call) -> Option<String> {
        let token = r.token();
        let owner = hash(token);
        let uid = self.session_user(a, &owner)?.to_owned();
        let cookie = r.session_cookie() == token;
        if owner == a.api_key_hash {
            // The master key serves loopback automation only, never proxied public traffic.
            if cookie || r.public() || !r.ip.is_loopback() {
                return None;
            }
            let client = Client::native(r).defaults("API client", "Automation");
            let api = self.api.get_or_insert_with(|| {
                Device::new(ADMIN, session_id(token), Kind::ApiKey, client.clone())
            });
            // A status poll must not relabel the client that started playback.
            if !matches!(
                r.path.as_str(),
                "/Sessions" | "/account/devices" | "/account"
            ) {
                api.label = client.device_name.clone();
                api.client = client;
            }
            api.last_used_at = Some(Utc::now());
        } else {
            let d = self.devices.get_mut(&owner)?;
            if cookie && !d.web() {
                return None;
            }
            let now = Utc::now();
            if !d.web() {
                d.last_used_at = Some(now);
            } else if d
                .last_used_at
                .is_none_or(|t| (now - t).num_seconds() >= 3600)
            {
                // Refresh browser sessions at most hourly, so browsing does not rewrite state.
                d.last_used_at = Some(now);
                self.touched = self.touched.wrapping_add(1);
            }
        }
        Some(uid)
    }

    pub(super) fn issue(&mut self, uid: &str, kind: Kind, client: Client) -> Result<String> {
        if !self.users.contains_key(uid) {
            return Err(NO);
        }
        let token = id() + &id();
        self.devices.insert(
            hash(&token),
            Device::new(uid, session_id(&token), kind, client),
        );
        Ok(token)
    }

    pub(super) fn mint_password(&mut self, uid: &str, label: &str) -> Result {
        let user = self.users.get(uid).ok_or(NO)?;
        let pw = password();
        let mut d = Device::new(
            uid,
            id(),
            Kind::AppPassword,
            Client::default().defaults("Jellyfin", label),
        );
        d.app = true;
        d.last_used_at = None;
        let mut result = d.metadata(user, &V::Null, false);
        result["Password"] = json!(pw);
        self.devices.insert(hash(&pw), d);
        ok(result)
    }

    pub(super) fn check_password(&self, name: &str, pw: &str) -> Result<String> {
        // Scan fixed-length digests without comparing plaintext or exiting on a matching prefix.
        let digest = hash(pw);
        let mut matched = subtle::Choice::from(0);
        for (key, d) in &self.devices {
            if d.app {
                matched |= key.as_bytes().ct_eq(digest.as_bytes());
            }
        }
        if !bool::from(matched) {
            return Err(NO);
        }
        let d = self.devices.get(&digest).ok_or(NO)?;
        if !self
            .users
            .get(&d.uid)
            .ok_or(NO)?
            .name
            .eq_ignore_ascii_case(name)
        {
            return Err(NO);
        }
        Ok(digest)
    }

    // Store a Jellyfin password as the user's revocable app password. A repeat replaces the hash.
    #[cfg(any(test, feature = "jellyfin-import"))]
    pub fn set_jellyfin_password(&mut self, uid: &str, raw: String) {
        if let Some(d) = self
            .devices
            .values_mut()
            .find(|d| d.uid == uid && d.jellyfin_hash.is_some())
        {
            d.jellyfin_hash = Some(raw);
            return;
        }
        let client = Client::default().defaults("Jellyfin", "Jellyfin password");
        let mut d = Device::new(uid, id(), Kind::AppPassword, client);
        d.app = true;
        d.last_used_at = None;
        d.jellyfin_hash = Some(raw);
        self.devices.insert(hash(&(id() + &id())), d);
    }

    // Keep an app signed in to Jellyfin signed in here, under the user's imported password, so
    // revoking that password ends it. False when the user has no imported password.
    #[cfg(feature = "jellyfin-import")]
    pub fn add_jellyfin_session(
        &mut self,
        uid: &str,
        jellyfin_uid: &str,
        token: &str,
        [app_name, device_name, version]: [String; 3],
    ) -> bool {
        let Some(password) = self
            .devices
            .values()
            .find(|d| d.uid == uid && d.jellyfin_hash.is_some())
            .map(|d| d.id.clone())
        else {
            return false;
        };
        let client = Client {
            app_name: short(&app_name),
            device_name: short(&device_name),
            version: short(&version),
        };
        let mut d = Device::new(uid, session_id(token), Kind::AppPassword, client);
        d.app_password_id = Some(password);
        d.jellyfin_uid = Some(guid(jellyfin_uid));
        d.last_used_at = None;
        self.devices.entry(hash(token)).or_insert(d);
        true
    }

    // The key and hash to verify outside the state lock.
    pub(super) fn jellyfin_password(&self, name: &str) -> Option<(String, JellyfinHash)> {
        self.devices.iter().find_map(|(key, d)| {
            let raw = d.jellyfin_hash.as_deref().filter(|_| d.app)?;
            let user = self.users.get(&d.uid)?;
            user.name
                .eq_ignore_ascii_case(name)
                .then(|| JellyfinHash::parse(raw))?
                .map(|h| (key.clone(), h))
        })
    }

    pub(super) fn app_login(&mut self, a: &App, r: &Call, digest: &str) -> Result {
        // Recheck revocation under the write lock before issuing a session.
        let d = self.devices.get_mut(digest).filter(|d| d.app).ok_or(NO)?;
        d.last_used_at = Some(Utc::now());
        d.client = Client::native(r).defaults("Jellyfin", &d.label);
        let uid = d.uid.clone();
        let client = d.client.clone();
        let password_id = d.id.clone();
        self.native_login(a, r, &uid, Some(password_id), client)
    }

    pub(super) fn native_passkey_login(&mut self, a: &App, r: &Call, uid: &str) -> Result {
        let client = Client::native(r).defaults("Corrosion", "Device");
        self.issue_native_session(a, r, uid, Kind::PasskeyNative, None, client)
    }

    pub(super) fn native_login(
        &mut self,
        a: &App,
        r: &Call,
        uid: &str,
        app_password_id: Option<String>,
        client: Client,
    ) -> Result {
        let kind = if app_password_id.is_some() {
            Kind::AppPassword
        } else {
            Kind::QuickConnect
        };
        self.issue_native_session(a, r, uid, kind, app_password_id, client)
    }

    fn issue_native_session(
        &mut self,
        a: &App,
        r: &Call,
        uid: &str,
        kind: Kind,
        app_password_id: Option<String>,
        client: Client,
    ) -> Result {
        let token = self.issue(uid, kind, client)?;
        let device = self.devices.get_mut(&hash(&token)).ok_or(NO)?;
        device.app_password_id = app_password_id;
        let user = self.users.get(uid).ok_or(NO)?;
        let mut session = r.session(uid, &token);
        device.enrich(&mut session, user);
        ok(
            json!({"AccessToken": token,"User": user.public(a,uid),"ServerId": info()["Id"],"SessionInfo": session}),
        )
    }

    pub(super) fn devices_for(&self, a: &App, uid: &str, all: bool, legacy: bool) -> Vec<V> {
        let playing = a.playback(self);
        let active: std::collections::HashSet<_> = self
            .devices
            .values()
            .filter_map(|d| d.app_password_id.as_deref())
            .collect();
        self.devices
            .values()
            .chain(self.api.iter().filter(|_| !legacy))
            .filter(|d| all || d.uid == uid)
            .filter_map(|d| {
                let title = playing
                    .iter()
                    .find(|s| s["Id"] == d.id)
                    .map_or(&V::Null, |s| &s["NowPlayingItem"]["Name"]);
                let mut meta = d.metadata(
                    self.users.get(&d.uid)?,
                    title,
                    !d.app || active.contains(d.id.as_str()),
                );
                meta["Id"] = json!(d.id);
                meta["Label"] = json!(d.label);
                meta["App"] = json!(d.app);
                meta["UserId"] = json!(d.uid);
                Some(meta)
            })
            .collect()
    }

    pub fn sessions(&self, a: &App) -> Vec<V> {
        let mut sessions = a.playback(self);
        for session in &mut sessions {
            if let Some(d) = self
                .devices
                .values()
                .chain(self.api.iter())
                .find(|d| session["Id"] == d.id)
                && let Some(user) = self.users.get(&d.uid)
            {
                d.enrich(session, user);
            }
        }
        sessions
    }
}
