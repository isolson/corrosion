use super::*;
use chrono::{DateTime, Utc};

const LIMIT: usize = 128;
struct Invite {
    id: String,
    uid: String,
    delegated: Option<String>,
    expires: DateTime<Utc>,
    registration: Option<(String, PasskeyRegistration)>,
}

impl Invite {
    fn metadata(&self, user: &User) -> V {
        json!({"id":self.id,"user_id":self.uid,"username":user.name,"expires_at":self.expires})
    }
}

// One outstanding registration per invite. Restarting the server invalidates all links.
#[derive(Default)]
pub(super) struct Invites(Map<String, Invite>);

impl Invites {
    fn purge(&mut self, db: &Db) {
        let now = Utc::now();
        self.0
            .retain(|_, i| i.expires > now && db.users.contains_key(&i.uid));
    }
    pub(super) fn manage(&mut self, a: &App, r: &Call, path: &[&str], caller: &str) -> Result {
        let db = a.db.lock().unwrap();
        self.purge(&db);
        let delegated = !db.admin_session(a, r, caller);
        if delegated && (!db.manage_users(a, r, caller) || r.method == "GET") {
            return Err(DENY);
        }
        match (r.method.as_str(), path) {
            ("GET", []) => ok(V::Array(
                self.0
                    .values()
                    .map(|i| i.metadata(&db.users[&i.uid]))
                    .collect(),
            )),
            ("POST", []) => {
                let uid = target(&r.body)?.ok_or(BAD)?;
                db.check_target(a, r, caller, uid)?;
                let user = db.users.get(uid).ok_or(MISS)?;
                if delegated && user.has_passkey() {
                    return Err(DENY);
                }
                if self.0.len() >= LIMIT {
                    return Err(Code::TOO_MANY_REQUESTS);
                }
                let token = id() + &id();
                let invite = Invite {
                    id: id(),
                    uid: uid.into(),
                    delegated: delegated.then(|| caller.to_owned()),
                    expires: Utc::now() + chrono::Duration::hours(24),
                    registration: None,
                };
                let mut data = invite.metadata(user);
                data["token"] = json!(token);
                data["url"] = json!(format!("/#invite={token}"));
                self.0.insert(hash(&token), invite);
                ok(data)
            }
            ("DELETE", [key]) => {
                let count = self.0.len();
                self.0.retain(|_, i| {
                    i.id != *key || (delegated && i.delegated.as_deref() != Some(caller))
                });
                if count == self.0.len() {
                    return Err(MISS);
                }
                empty()
            }
            _ => Err(MISS),
        }
    }

    pub(super) fn redeem(&mut self, a: &App, r: &Call, token: &str, action: &str) -> Result {
        let db = a.db.lock().unwrap();
        self.purge(&db);
        let digest = hash(token);
        let invite = self.0.get_mut(&digest).ok_or(MISS)?;
        let user = &db.users[&invite.uid];
        match action {
            "inspect" => ok(json!({"username":user.name,"expires_at":invite.expires})),
            "start" => {
                let (options, state) = a.auth.registration(&invite.uid, user)?;
                let flow = id();
                invite.registration = Some((flow.clone(), state));
                ok(json!({"flow":flow,"options":options}))
            }
            "finish" => {
                let (flow, state) = invite.registration.as_ref().ok_or(NO)?;
                if r.body["flow"] != *flow {
                    return Err(NO);
                }
                drop(db);
                let key = a.auth.verify_registration(&r.body, state)?;
                // Keep the invite lock through commit. A failed write leaves the link usable.
                let session = change(a, |db| {
                    if invite.expires <= Utc::now() {
                        return Err(MISS);
                    }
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
                    db.issue(&invite.uid, Kind::PasskeyWeb, Client::web(r))
                })?;
                self.0.remove(&digest);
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
        auth.invites
            .lock()
            .unwrap()
            .0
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
        assert_eq!(auth.invites.lock().unwrap().0.len(), LIMIT);
        assert_eq!(auth.passkeys.pending().len(), 1);
        #[cfg(feature = "oidc")]
        assert_eq!(auth.identities.pending().len(), 1);
    }
}
