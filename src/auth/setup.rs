// First-boot admin setup code. It exists only while the admin has no passkey.
use super::*;
use rand::{RngExt, rand_core::UnwrapErr, rngs::SysRng};
use subtle::ConstantTimeEq;

const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const LIFETIME: i64 = 24 * 3600;
const TRIES: u32 = 5;

// Only the digest is stored. Five wrong guesses burn the code.
#[derive(Serialize, Deserialize, Clone)]
pub struct SetupCode {
    hash: String,
    pub(crate) expires_at: i64,
    attempts: u32,
}

fn normalize(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase()
}

impl Db {
    pub(crate) fn setup_open(&self) -> bool {
        self.users.get(ADMIN).is_some_and(|u| !u.has_passkey())
    }
    pub(crate) fn setup_active(&self) -> bool {
        let now = chrono::Utc::now().timestamp();
        self.setup_open()
            && self
                .setup_code
                .as_ref()
                .is_some_and(|c| c.expires_at > now && c.attempts < TRIES)
    }
    fn setup_matches(&self, digest: &str) -> bool {
        self.setup_active() && self.setup_code.as_ref().is_some_and(|c| c.hash == digest)
    }
    // Replace any earlier code. Return the plaintext once.
    pub(crate) fn mint_setup(&mut self) -> Result<String> {
        if !self.setup_open() {
            return Err(DENY);
        }
        let raw: String = (0..10)
            .map(|_| ALPHABET[UnwrapErr(SysRng).random_range(0..ALPHABET.len())] as char)
            .collect();
        self.setup_code = Some(SetupCode {
            hash: hash(&raw),
            expires_at: chrono::Utc::now().timestamp() + LIFETIME,
            attempts: 0,
        });
        Ok(format!("{}-{}", &raw[..5], &raw[5..]))
    }
    // The stored digest on a match. None on a wrong code, which the caller must persist.
    fn check_setup(&mut self, code: &str) -> Result<Option<String>> {
        if !self.setup_active() {
            return Err(MISS);
        }
        let stored = self.setup_code.as_mut().ok_or(MISS)?;
        let digest = hash(&normalize(code));
        if bool::from(stored.hash.as_bytes().ct_eq(digest.as_bytes())) {
            return Ok(Some(digest));
        }
        stored.attempts += 1;
        if stored.attempts >= TRIES {
            self.setup_code = None;
        }
        Ok(None)
    }
}

pub(super) fn mint(a: &App) -> Result {
    let code = change(a, Db::mint_setup)?;
    ok(json!({"code":code,"expires_in":LIFETIME,"url":"/#setup"}))
}

pub(super) fn start(a: &App, r: &Call) -> Result {
    a.auth.login_starts.hit(r.ip, 15)?;
    let code = r.body["code"].as_str().ok_or(BAD)?;
    let digest = change(a, |db| db.check_setup(code))?.ok_or(NO)?;
    let db = a.db.lock().unwrap();
    let (options, state) = a
        .auth
        .registration(ADMIN, db.users.get(ADMIN).ok_or(MISS)?)?;
    let flow = id();
    a.auth
        .passkeys
        .insert(flow.clone(), Flow::Setup(digest, state));
    ok(json!({"challenge_id":flow,"flow":flow,"options":options}))
}

pub(super) fn finish(a: &App, r: &Call) -> Result {
    a.auth.login_starts.hit(r.ip, 15)?;
    let b = &r.body;
    let flow = b["challenge_id"]
        .as_str()
        .or(b["flow"].as_str())
        .ok_or(BAD)?;
    if !a.db.lock().unwrap().setup_active() {
        return Err(MISS);
    }
    let Flow::Setup(digest, state) = a.auth.passkeys.take(flow)? else {
        return Err(NO);
    };
    let key = a.auth.verify_registration(b, &state)?;
    // Re-check under the lock. Adding the admin passkey burns the code.
    let session = change(a, |db| {
        if !db.setup_matches(&digest) {
            return Err(MISS);
        }
        db.add_key(ADMIN, key)?;
        db.issue(ADMIN, Kind::PasskeyWeb, Client::web(r))
    })?;
    Ok(session_cookie(
        a,
        Code::NO_CONTENT.into_response(),
        &session,
    ))
}
