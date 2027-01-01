use super::*;
use chrono::{DateTime, Utc};

const LIMIT: usize = 128;

#[derive(Serialize, Deserialize, Clone)]
pub struct Invite {
    pub(super) id: String,
    pub(super) uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delegated: Option<String>,
    pub(super) expires: DateTime<Utc>,
}

impl Invite {
    fn metadata(&self, user: &User) -> V {
        json!({"id":self.id,"user_id":self.uid,"username":user.name,"expires_at":self.expires})
    }
    pub(super) fn active(&self, db: &Db, now: DateTime<Utc>) -> bool {
        self.expires > now && db.users.contains_key(&self.uid)
    }
}

fn purge_db(db: &mut Db, now: DateTime<Utc>) {
    db.invites
        .retain(|_, i| i.expires > now && db.users.contains_key(&i.uid));
}

// One outstanding WebAuthn registration ceremony per invite. Invites persist in state.json across restarts.
#[derive(Default)]
pub(super) struct Invites {
    registrations: Map<String, (String, PasskeyRegistration)>,
}

impl Invites {
    fn prune_registrations(&mut self, db: &Db, now: DateTime<Utc>) {
        self.registrations
            .retain(|digest, _| db.invites.get(digest).is_some_and(|i| i.active(db, now)));
    }
    pub(super) fn manage(&mut self, a: &App, r: &Call, path: &[&str], caller: &str) -> Result {
        let now = Utc::now();
        {
            let db = a.db.lock().unwrap();
            let delegated = !db.admin_session(a, r, caller);
            if delegated && (!db.manage_users(a, r, caller) || r.method == "GET") {
                return Err(DENY);
            }
            if r.method == "GET" && path.is_empty() {
                self.prune_registrations(&db, now);
                return ok(V::Array(
                    db.invites
                        .values()
                        .filter(|i| i.active(&db, now))
                        .map(|i| i.metadata(&db.users[&i.uid]))
                        .collect(),
                ));
            }
        }
        match (r.method.as_str(), path) {
            ("POST", []) => {
                let uid = target(&r.body)?.ok_or(BAD)?;
                let data = change(a, |db| {
                    let now = Utc::now();
                    purge_db(db, now);
                    let delegated = !db.admin_session(a, r, caller);
                    if delegated && !db.manage_users(a, r, caller) {
                        return Err(DENY);
                    }
                    db.check_target(a, r, caller, uid)?;
                    let user = db.users.get(uid).ok_or(MISS)?;
                    if delegated && user.has_passkey() {
                        return Err(DENY);
                    }
                    if db.invites.len() >= LIMIT {
                        return Err(Code::TOO_MANY_REQUESTS);
                    }
                    let token = id() + &id();
                    let invite = Invite {
                        id: id(),
                        uid: uid.into(),
                        delegated: delegated.then(|| caller.to_owned()),
                        expires: now + chrono::Duration::hours(24),
                    };
                    let mut data = invite.metadata(user);
                    data["token"] = json!(token);
                    data["url"] = json!(format!("/#invite={token}"));
                    db.invites.insert(hash(&token), invite);
                    Ok(data)
                })?;
                self.prune_registrations(&a.db.lock().unwrap(), Utc::now());
                ok(data)
            }
            ("DELETE", [key]) => {
                let removed = change(a, |db| {
                    let now = Utc::now();
                    purge_db(db, now);
                    let delegated = !db.admin_session(a, r, caller);
                    if delegated && !db.manage_users(a, r, caller) {
                        return Err(DENY);
                    }
                    let count = db.invites.len();
                    let mut removed = Vec::new();
                    db.invites.retain(|digest, i| {
                        let keep =
                            i.id != *key || (delegated && i.delegated.as_deref() != Some(caller));
                        if !keep {
                            removed.push(digest.clone());
                        }
                        keep
                    });
                    if count == db.invites.len() {
                        return Err(MISS);
                    }
                    Ok(removed)
                })?;
                for digest in removed {
                    self.registrations.remove(&digest);
                }
                empty()
            }
            _ => Err(MISS),
        }
    }

    pub(super) fn redeem(&mut self, a: &App, r: &Call, token: &str, action: &str) -> Result {
        let now = Utc::now();
        let digest = hash(token);
        let db = a.db.lock().unwrap();
        self.prune_registrations(&db, now);
        let invite = db
            .invites
            .get(&digest)
            .filter(|i| i.active(&db, now))
            .ok_or(MISS)?;
        let user = &db.users[&invite.uid];
        match action {
            "inspect" => ok(json!({"username":user.name,"expires_at":invite.expires})),
            "start" => {
                let (options, state) = a.auth.registration(&invite.uid, user)?;
                let flow = id();
                self.registrations.insert(digest, (flow.clone(), state));
                ok(json!({"flow":flow,"options":options}))
            }
            "finish" => {
                let (flow, state) = self.registrations.get(&digest).ok_or(NO)?;
                if r.body["flow"] != *flow {
                    return Err(NO);
                }
                drop(db);
                let key = a.auth.verify_registration(&r.body, state)?;
                // Keep the invite lock through commit. A failed write leaves the link usable.
                let session = change(a, |db| {
                    let now = Utc::now();
                    purge_db(db, now);
                    let invite = db.invites.get(&digest).ok_or(MISS)?.clone();
                    if let Some(issuer) = &invite.delegated
                        && (!db.users.get(issuer).is_some_and(|u| u.manager)
                            || db.is_admin(&invite.uid)
                            || db
                                .users
                                .get(&invite.uid)
                                .is_none_or(|u| u.manager || u.has_passkey()))
                    {
                        return Err(DENY);
                    }
                    db.add_key(&invite.uid, key)?;
                    let session = db.issue(&invite.uid, Kind::PasskeyWeb, Client::web(r))?;
                    db.invites.remove(&digest);
                    Ok(session)
                })?;
                self.registrations.remove(&digest);
                Ok(session_cookie(
                    a,
                    Code::NO_CONTENT.into_response(),
                    &session,
                ))
            }
            _ => Err(MISS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Site, expect};
    #[tokio::test]
    async fn expiry_after_start_and_capacity_preserve_independent_challenges() {
        let s = Site::new(json!({})).await;
        let mint = || {
            s.req("POST", "/account/invites")
                .json(&json!({"user_id":ADMIN}))
        };
        let link = crate::tests::value(mint()).await;
        let redeem = |action: &str| {
            s.public("POST", &format!("/auth/invite/{action}"))
                .json(&json!({"token":link["token"]}))
        };
        expect(redeem("start"), 200).await;
        let auth = &s.app.auth;
        s.app
            .db
            .lock()
            .unwrap()
            .invites
            .values_mut()
            .next()
            .unwrap()
            .expires = Utc::now() - chrono::Duration::seconds(1);
        for action in ["finish", "start", "inspect"] {
            expect(redeem(action), 404).await;
        }
        expect(s.req("POST", "/auth/passkey/register"), 200).await;
        #[cfg(feature = "oidc")]
        auth.identities.insert(
            id(),
            (
                Nonce::new_random(),
                PkceCodeChallenge::new_random_sha256().1,
            ),
        );
        for _ in 0..LIMIT {
            expect(mint(), 200).await;
        }
        expect(mint(), 429).await;
        assert_eq!(s.app.db.lock().unwrap().invites.len(), LIMIT);
        assert_eq!(auth.passkeys.pending().len(), 1);
        #[cfg(feature = "oidc")]
        assert_eq!(auth.identities.pending().len(), 1);
    }
}
