use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};

#[tokio::test]
async fn quick_connect_one_use_and_revocation() {
    let s = Site::new(json!({})).await;
    assert_eq!(value(s.public("GET", "/QuickConnect/Enabled")).await, true);
    let tv = value(s.public("POST", "/QuickConnect/Initiate")).await;
    let code = tv["Code"].as_str().unwrap();
    assert!(code.len() == 6 && code.bytes().all(|x| x.is_ascii_digit()));
    let poll = format!(
        "/QuickConnect/Connect?Secret={}",
        tv["Secret"].as_str().unwrap()
    );
    let approve = format!("/QuickConnect/Authorize?Code={code}");
    assert_eq!(value(s.public("GET", &poll)).await["Authenticated"], false);
    expect(s.public("POST", &approve), 401).await;
    s.post(&approve, json!({})).await;
    assert_eq!(value(s.public("GET", &poll)).await["Authenticated"], true);
    let exchange = || {
        s.public("POST", "/Users/AuthenticateWithQuickConnect")
            .json(&tv)
    };
    let auth = value(exchange()).await;
    expect(exchange(), 401).await;
    let me = || {
        s.public("GET", "/Users/Me")
            .header("x-emby-token", auth["AccessToken"].as_str().unwrap())
    };
    assert_eq!(value(me()).await["Id"], ADMIN);
    let pw = s.post("/account/passwords", json!({"Label":"TV"})).await;
    for device in s.get("/account").await["Devices"].as_array().unwrap() {
        expect(
            s.req(
                "DELETE",
                &format!("/account/devices/{}", device["Id"].as_str().unwrap()),
            ),
            204,
        )
        .await;
    }
    expect(me(), 401).await;
    expect(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"admin","Pw":pw["Password"]})),
        401,
    )
    .await;
}
fn client_data(kind: &str, f: &V) -> String {
    json!({
        "type": format!("webauthn.{kind}"),
        "origin": "https://tv.example.com",
        "challenge": f["options"]["publicKey"]["challenge"],
        "crossOrigin": false
    })
    .to_string()
}
fn credential(raw: &str, f: &V, response: V) -> V {
    json!({
        "flow": f["flow"],
        "credential": {"id": raw,
        "rawId": raw,
        "type": "public-key",
        "response": response}
    })
}
pub(super) fn registration(flow: &V) -> (V, p256::ecdsa::SigningKey) {
    registration_with_fault(flow, "")
}
fn registration_with_fault(flow: &V, fault: &str) -> (V, p256::ecdsa::SigningKey) {
    use p256::{ecdsa::SigningKey, elliptic_curve::Generate};
    let key = SigningKey::generate();
    let point = key.verifying_key().to_sec1_point(false);
    let credential_id = Uuid::new_v4();
    let raw = B64.encode(credential_id.as_bytes());
    let rp = Sha256::digest(if fault == "rp" {
        "wrong.invalid"
    } else {
        "tv.example.com"
    });
    let mut client = client_data("create", flow);
    if fault == "origin" {
        client = client.replace("tv.example.com", "wrong.invalid");
    }
    // None attestation with a COSE P-256 public key and the UV, UP and AT flags.
    let mut data = rp.to_vec();
    data.extend([0x45, 0, 0, 0, 0]);
    data.extend([0; 16]);
    data.extend([0, 16]);
    data.extend(credential_id.as_bytes());
    data.extend([0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32]);
    data.extend(point.x().unwrap());
    data.extend([0x22, 0x58, 32]);
    data.extend(point.y().unwrap());
    let mut cbor = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
    cbor.push(data.len() as u8);
    cbor.extend(data);
    let registration = credential(
        &raw,
        flow,
        json!({"clientDataJSON":B64.encode(client),"attestationObject":B64.encode(cbor)}),
    );
    (registration, key)
}
// A browser session cookie: bootstrap for the admin, a redeemed invite for anyone else.
pub(super) async fn browser(s: &Site, uid: &V) -> String {
    let res = if uid == ADMIN {
        expect(s.req("POST", "/auth/bootstrap"), 204).await
    } else {
        let link = s.post("/account/invites", json!({"user_id":uid})).await;
        let flow = value(
            s.public("POST", "/auth/invite/start")
                .json(&json!({"token":link["token"]})),
        )
        .await;
        let (mut reg, _) = registration(&flow);
        reg["token"] = link["token"].clone();
        expect(s.public("POST", "/auth/invite/finish").json(&reg), 204).await
    };
    let set = res.headers()["set-cookie"].to_str().unwrap();
    set.split(';').next().unwrap().to_owned()
}
#[tokio::test]
async fn webauthn_registration_signed_assertion_and_replay() {
    use p256::ecdsa::{Signature, signature::Signer};
    let s = Site::new(json!({})).await;
    let flow = s.post("/auth/passkey/register", json!({})).await;
    let finish = "/auth/passkey/finish";
    let (registration, key) = registration(&flow);
    let raw = registration["credential"]["id"].as_str().unwrap();
    let rp = Sha256::digest("tv.example.com");
    expect(s.req("POST", finish).json(&registration), 204).await;
    let begin = || {
        value(
            s.public("POST", "/auth/passkey/login")
                .json(&json!({"Username":"admin"})),
        )
    };
    let signed = |f: &V, count: u32, fault: &str| {
        let mut c = client_data("get", f);
        if fault == "origin" {
            c = c.replace("tv.example.com", "wrong.invalid")
        }
        let mut data = if fault == "rp" {
            Sha256::digest("wrong.invalid").to_vec()
        } else {
            rp.to_vec()
        };
        data.push(5);
        data.extend(count.to_be_bytes());
        let sig: Signature = key.sign(&[data.clone(), Sha256::digest(&c).to_vec()].concat());
        let mut signature = sig.to_der().as_bytes().to_vec();
        if fault == "signature" {
            *signature.last_mut().unwrap() ^= 1;
        }
        credential(
            raw,
            f,
            json!({"authenticatorData":B64.encode(data),"clientDataJSON":B64.encode(c),"signature":B64.encode(signature)}),
        )
    };
    let send = |assertion: &V| s.public("POST", finish).json(assertion);
    for fault in ["origin", "rp", "signature"] {
        expect(send(&signed(&begin().await, 1, fault)), 401).await;
    }
    let stale = begin().await;
    let good = signed(&begin().await, 5, "");
    let res = expect(send(&good), 204).await;
    assert!(res.headers().contains_key("set-cookie"));
    expect(send(&good), 401).await;
    expect(send(&signed(&stale, 4, "")), 401).await;
    expect(send(&signed(&begin().await, 3, "")), 401).await;
    let one = signed(&begin().await, 6, "");
    let two = signed(&begin().await, 6, "");
    let (a, b) = tokio::join!(send(&one).send(), send(&two).send());
    let mut statuses = [a.unwrap().status().as_u16(), b.unwrap().status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [204, 401]);
}

#[cfg(feature = "oidc")]
#[tokio::test]
async fn mock_oidc_discovery_pkce_state_nonce_and_subject() {
    use rsa::{Generate, PrivateKey, traits::PublicKeyParts};
    let key = PrivateKey::generate();
    let jwks = json!({
        "keys": [{"kty": "RSA",
        "kid": "test",
        "use": "sig",
        "alg": "RS256",
        "n": B64.encode(key.n_bytes()),
        "e": B64.encode(key.e_bytes())}]
    });
    let provider = Arc::new(Mutex::new(String::new()));
    let expected = Arc::new(Mutex::new((String::new(), String::new())));
    let mock=Router::new().fallback({
        let expected=expected.clone();
        let provider=provider.clone();
        let key=Arc::new(key);
        move |req:Request|{
            let iss=provider.lock().unwrap().clone();
            let expected=expected.clone();
            let key=key.clone();
            let jwks=jwks.clone();
            async move{
                match req.uri().path(){
                    "/.well-known/openid-configuration"=>ok(json!({
                        "issuer": iss,
                        "authorization_endpoint": format!("{iss}/authorize"),
                        "token_endpoint": format!("{iss}/token"),
                        "jwks_uri": format!("{iss}/keys"),
                        "response_types_supported": ["code"],
                        "subject_types_supported": ["public"],
                        "id_token_signing_alg_values_supported": ["RS256"]
                    })),
                    "/keys"=>ok(jwks),
                    "/token"=>{
                        let body=axum::body::to_bytes(req.into_body(),4096).await.unwrap();
                        let q=url::form_urlencoded::parse(&body).into_owned().collect::<Map<_,_>>();
                        let (nonce,challenge)=expected.lock().unwrap().clone();
                        if B64.encode(Sha256::digest(&q["code_verifier"]))!=challenge{return Err(BAD)}
                        let now=chrono::Utc::now().timestamp();
                        let mut claims=json!({"iss":iss,"aud":"local","sub":"member","nonce":nonce,"iat":now,"exp":now+60});
                        match q["code"].as_str(){
                            "issuer"=>claims["iss"]=json!("https://wrong.invalid"),
                            "audience"=>claims["aud"]=json!("other"),
                            "expired"=>claims["exp"]=json!(now-3600),
                            _=>{}
                        }
                        let header=B64.encode(json!({"alg":"RS256","kid":"test"}).to_string());
                        let data=format!("{header}.{}",B64.encode(claims.to_string()));
                        let mut sig = key.pkcs1v15_sign::<rsa::sha2::Sha256>(data.as_bytes()).unwrap();
                        if q["code"] == "signature" {
                            sig[0] ^= 1;
                        }
                        ok(json!({
                            "token_type":"Bearer",
                            "access_token":id(),
                            "id_token":format!("{data}.{}",B64.encode(sig))
                        }))
                    },
                    _=>Err(MISS)
                }
            }
        }
    });
    let issuer = serve(mock).await;
    *provider.lock().unwrap() = issuer.clone();
    let s = Site::new(
        json!({"oidc":{"issuer":issuer,"client_id":"local","subjects":{"member":"admin"}}}),
    )
    .await;
    for fault in [
        "issuer",
        "audience",
        "expired",
        "signature",
        "nonce",
        "pkce",
        "ok",
    ] {
        let valid = fault == "ok";
        let start = expect(s.public("GET", "/auth/oidc"), 303).await;
        let url = url::Url::parse(start.headers()["location"].to_str().unwrap()).unwrap();
        let params = url.query_pairs().into_owned().collect::<Map<_, _>>();
        assert_eq!(params["code_challenge_method"], "S256");
        *expected.lock().unwrap() = (
            if fault != "nonce" {
                params["nonce"].clone()
            } else {
                id()
            },
            if fault == "pkce" {
                id()
            } else {
                params["code_challenge"].clone()
            },
        );
        let path = format!("/auth/oidc/callback?code={fault}&state={}", params["state"]);
        expect(s.public("GET", &path), 401).await;
        expect(
            s.public("GET", &path)
                .header("cookie", format!("oidc={}", id())),
            401,
        )
        .await;
        let send = || {
            s.public("GET", &path).header(
                "cookie",
                start.headers()["set-cookie"]
                    .to_str()
                    .unwrap()
                    .split(';')
                    .next()
                    .unwrap(),
            )
        };
        let res = expect(send(), if valid { 303 } else { 401 }).await;
        if valid {
            let cookie = res.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap();
            assert_eq!(
                value(s.public("GET", "/Users/Me").header("cookie", cookie)).await["Id"],
                ADMIN
            );
            assert!(
                s.get("/account/devices")
                    .await
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|d| d["kind"] == "oidc_web" && d["username"] == "admin")
            );
        }
        expect(send(), 401).await;
    }
}

#[tokio::test]
async fn quick_connect_flood_isolated_and_failed_codes_charge_only_the_caller() {
    let s = Site::new(json!({})).await;
    // The local proxy names the client. Each client has its own limits.
    let from = |ip: &str| {
        s.public("POST", "/QuickConnect/Initiate")
            .header("x-corrosion-public", "1")
            .header("x-real-ip", ip)
    };
    let tv = value(from("198.51.100.2")).await;
    for _ in 0..10 {
        expect(from("203.0.113.9"), 200).await;
    }
    for _ in 0..10 {
        expect(from("203.0.113.9"), 429).await;
    }
    // One client holds at most 8 pending codes and never evicts another client's.
    assert_eq!(s.app.auth.pending_for("203.0.113.9".parse().unwrap()), 8);
    let neighbour = value(from("198.51.100.2")).await;
    let poll = |tv: &V| {
        s.public(
            "GET",
            &format!(
                "/QuickConnect/Connect?Secret={}",
                tv["Secret"].as_str().unwrap()
            ),
        )
    };
    for code in [&tv, &neighbour] {
        assert_eq!(value(poll(code)).await["Authenticated"], false);
    }
    // Without the proxy marker, a spoofed X-Real-IP is ignored.
    for _ in 0..10 {
        expect(
            s.public("POST", "/QuickConnect/Initiate")
                .header("x-real-ip", "198.51.100.2"),
            200,
        )
        .await;
    }
    expect(s.public("POST", "/QuickConnect/Initiate"), 429).await;
    expect(from("198.51.100.2"), 200).await;
    expect(s.req("POST", "/auth/passkey/register"), 200).await;
    let viewer = s.post("/account/users", json!({"Username":"viewer"})).await;
    let pw = s
        .post("/account/passwords", json!({"user_id":viewer["Id"]}))
        .await;
    let login = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"viewer","Pw":pw["Password"]})),
    )
    .await;
    // A TV session cannot approve another TV.
    expect(
        s.public("POST", "/QuickConnect/Authorize?code=invalid")
            .header("x-emby-token", login["AccessToken"].as_str().unwrap()),
        403,
    )
    .await;
    let cookie = browser(&s, &viewer["Id"]).await;
    let bad = || {
        s.public("POST", "/QuickConnect/Authorize?code=invalid")
            .header("cookie", &cookie)
    };
    for _ in 0..10 {
        expect(bad(), 404).await;
    }
    expect(bad(), 429).await;
    expect(
        s.req(
            "POST",
            &format!(
                "/QuickConnect/Authorize?Code={}",
                tv["Code"].as_str().unwrap()
            ),
        ),
        200,
    )
    .await;
    let auth=value(s.public("POST","/Users/AuthenticateWithQuickConnect").json(&tv)
    .header("authorization",r#"MediaBrowser Client="TV, Client", Device="Test \"Room\"", DeviceId="living-room""#)).await;
    let user = &auth["User"];
    assert!(Uuid::parse_str(user["Id"].as_str().unwrap()).is_ok());
    assert_eq!(user["Policy"]["IsAdministrator"], true);
    assert!(user["Configuration"].is_object());
    let session = &auth["SessionInfo"];
    assert_eq!(session["Client"], "TV, Client");
    assert_eq!(session["DeviceName"], "Test \"Room\"");
    assert_eq!(session["DeviceId"], "living-room");
    assert_eq!(session["UserId"], user["Id"]);
    assert!(
        session["PlayState"].is_object()
            && session["Id"].is_string()
            && session.get("NowPlayingItem").is_some()
    );
}

#[tokio::test]
async fn invite_is_private_bound_to_one_user_and_single_use() {
    let s = Site::new(json!({})).await;
    let user = s.post("/account/users", json!({"Username":"Junior"})).await;
    let mint = || s.post("/account/invites", json!({"user_id":user["Id"]}));
    expect(s.public("POST", "/account/invites"), 401).await;
    expect(
        s.req("POST", "/account/invites")
            .json(&json!({"user_id":id()})),
        404,
    )
    .await;
    let link = mint().await;
    let token = link["token"].as_str().unwrap();
    assert!(link["url"] == format!("/#invite={token}"));
    assert_eq!(link["user_id"], user["Id"]);
    let expiry =
        chrono::DateTime::parse_from_rfc3339(link["expires_at"].as_str().unwrap()).unwrap();
    assert!((86390..=86400).contains(&(expiry.to_utc() - chrono::Utc::now()).num_seconds()));
    let listed = s.get("/account/invites").await;
    assert_eq!(listed[0]["id"], link["id"]);
    assert!(!listed.to_string().contains(token));
    // Even a valid invite must not work in a URL.
    for (method, suffix) in [("GET", ""), ("POST", "/start"), ("POST", "/finish")] {
        expect(
            s.public(method, &format!("/auth/invite/{token}{suffix}")),
            404,
        )
        .await;
    }
    expect(
        s.public("POST", &format!("/auth/invite/inspect?token={token}")),
        400,
    )
    .await;
    let redeem = |action: &str, secret: &V, mut body: V| {
        body["token"] = secret.clone();
        s.public("POST", &format!("/auth/invite/{action}"))
            .header("user-agent", "Firefox/123 Linux")
            .json(&body)
    };
    let inspect = || redeem("inspect", &link["token"], json!({}));
    assert_eq!(
        value(inspect()).await,
        json!({"username":"Junior","expires_at":link["expires_at"]})
    );
    let start = || value(redeem("start", &link["token"], json!({})));
    let finish = |body: &V| redeem("finish", &link["token"], body.clone());
    let (old, _) = registration(&start().await);
    let flow = start().await;
    let (reg, _) = registration(&flow);
    for fault in ["origin", "rp"] {
        let (invalid, _) = registration_with_fault(&flow, fault);
        expect(finish(&invalid), 401).await;
        expect(inspect(), 200).await;
    }
    expect(finish(&old), 401).await;
    let mut wrong_challenge = old;
    wrong_challenge["flow"] = reg["flow"].clone();
    expect(finish(&wrong_challenge), 401).await;
    expect(finish(&json!({"flow":reg["flow"],"credential":{}})), 400).await;
    expect(s.public("POST", "/auth/passkey/finish").json(&reg), 401).await;
    let other = mint().await;
    expect(redeem("finish", &other["token"], reg.clone()), 401).await;
    let (a, b) = tokio::join!(finish(&reg).send(), finish(&reg).send());
    let mut replies = [a.ok().unwrap(), b.ok().unwrap()];
    replies.sort_by_key(|r| r.status());
    assert_eq!(replies[0].status(), 204);
    assert_eq!(replies[1].status(), 404);
    let cookie = replies[0].headers()["set-cookie"].to_str().unwrap();
    assert!(
        cookie.contains("Secure") && cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax")
    );
    let as_user = |method, path: &str| {
        s.public(method, path)
            .header("cookie", cookie.split(';').next().unwrap())
    };
    assert_eq!(value(as_user("GET", "/Users/Me")).await["Id"], user["Id"]);
    let devices = value(as_user("GET", "/account/devices")).await;
    assert_eq!(devices.as_array().unwrap().len(), 1);
    assert_eq!(devices[0]["kind"], "passkey_web");
    assert_eq!(devices[0]["device_name"], "Firefox on Linux");
    assert_eq!(devices[0]["username"], "Junior");
    expect(inspect(), 404).await;
    expect(finish(&reg), 404).await;
    let revoke = format!("/account/invites/{}", other["id"].as_str().unwrap());
    for (method, path) in [
        ("GET", "/account/invites"),
        ("POST", "/account/invites"),
        ("DELETE", &revoke),
    ] {
        expect(
            as_user(method, path).json(&json!({"user_id":user["Id"]})),
            403,
        )
        .await;
    }
    let other_flow = value(redeem("start", &other["token"], json!({}))).await;
    let (other_reg, _) = registration(&other_flow);
    expect(s.req("DELETE", &revoke), 204).await;
    expect(redeem("finish", &other["token"], other_reg), 404).await;
    for invalid in [&link["token"], &other["token"], &json!(id())] {
        for action in ["inspect", "start", "finish"] {
            expect(redeem(action, invalid, json!({})), 404).await;
        }
    }
    assert_eq!(s.get("/account/invites").await, json!([]));
    assert!(
        !fs::read_to_string(&s.app.cfg.state)
            .unwrap()
            .contains(token)
    );
    let login = value(
        s.public("POST", "/auth/passkey/login")
            .json(&json!({"Username":"Junior"})),
    )
    .await;
    assert_eq!(
        login["options"]["publicKey"]["allowCredentials"][0]["id"],
        reg["credential"]["id"]
    );
}

#[tokio::test]
async fn invites_persist_across_restarts_and_respect_revocation_expiry_and_single_use() {
    let s = Site::new(json!({})).await;
    let aaron = s.post("/account/users", json!({"Username":"Aaron"})).await;
    let temp = s.post("/account/users", json!({"Username":"Temp"})).await;
    let manager = s
        .post(
            "/account/users",
            json!({"Username":"Manager","IsUserManager":true}),
        )
        .await;
    let guest = s.post("/account/users", json!({"Username":"Guest"})).await;
    let manager_cookie = browser(&s, &manager["Id"]).await;

    let kept = s
        .post("/account/invites", json!({"user_id":aaron["Id"]}))
        .await;
    let revoked = s
        .post("/account/invites", json!({"user_id":aaron["Id"]}))
        .await;
    let orphaned = s
        .post("/account/invites", json!({"user_id":temp["Id"]}))
        .await;
    let delegated = value(
        s.public("POST", "/account/invites")
            .header("cookie", &manager_cookie)
            .header("origin", &s.app.cfg.origin)
            .json(&json!({"user_id":guest["Id"]})),
    )
    .await;

    // Explicit revocation and user deletion remove their invites from persisted state.
    expect(
        s.req(
            "DELETE",
            &format!("/account/invites/{}", revoked["id"].as_str().unwrap()),
        ),
        204,
    )
    .await;
    expect(
        s.req(
            "DELETE",
            &format!("/account/users/{}", temp["Id"].as_str().unwrap()),
        ),
        204,
    )
    .await;

    // Plaintext tokens are never written to state.json; only digests are persisted.
    let saved = fs::read_to_string(&s.app.cfg.state).unwrap();
    for link in [&kept, &revoked, &orphaned, &delegated] {
        assert!(!saved.contains(link["token"].as_str().unwrap()));
    }

    // Add an already-expired invite directly into state.json to verify pruning on restart.
    let expired_token = id() + &id();
    let mut raw_state: V = serde_json::from_str(&saved).unwrap();
    raw_state["invites"][hash(&expired_token)] = json!({
        "id": id(),
        "uid": aaron["Id"],
        "expires": (chrono::Utc::now() - chrono::Duration::seconds(5)).to_rfc3339(),
    });
    fs::write(&s.app.cfg.state, serde_json::to_vec(&raw_state).unwrap()).unwrap();

    // Restart with a brand-new Server instance reading the same state.json.
    let restart = || async {
        let cfg = json!({
            "movies": s.app.cfg.movies,
            "state": s.app.cfg.state,
            "api_key": s.app.cfg.api_key,
            "origin": s.app.cfg.origin,
        });
        let server = Server::new(serde_json::from_value(cfg).unwrap());
        serve(server.router()).await
    };
    let base1 = restart().await;
    let listed = value(
        s.http
            .get(format!("{base1}/account/invites"))
            .header("x-emby-token", &s.app.cfg.api_key),
    )
    .await;
    let listed_ids: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(listed_ids.len(), 2);
    assert!(listed_ids.contains(&kept["id"].as_str().unwrap()));
    assert!(listed_ids.contains(&delegated["id"].as_str().unwrap()));

    // Revoked, deleted-user, and expired invites stay rejected after restart.
    for token in [
        revoked["token"].as_str().unwrap(),
        orphaned["token"].as_str().unwrap(),
        expired_token.as_str(),
    ] {
        expect(
            s.http
                .post(format!("{base1}/auth/invite/inspect"))
                .json(&json!({"token":token})),
            404,
        )
        .await;
    }

    // Active invite survives restart and completes WebAuthn registration cleanly.
    let inspected = value(
        s.http
            .post(format!("{base1}/auth/invite/inspect"))
            .json(&json!({"token":kept["token"]})),
    )
    .await;
    assert_eq!(inspected["username"], "Aaron");
    assert_eq!(inspected["expires_at"], kept["expires_at"]);

    let flow = value(
        s.http
            .post(format!("{base1}/auth/invite/start"))
            .json(&json!({"token":kept["token"]})),
    )
    .await;
    let (mut reg, _) = registration(&flow);
    reg["token"] = kept["token"].clone();
    let res = expect(
        s.http
            .post(format!("{base1}/auth/invite/finish"))
            .json(&reg),
        204,
    )
    .await;
    let cookie = res.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    assert_eq!(
        value(
            s.http
                .get(format!("{base1}/Users/Me"))
                .header("cookie", &cookie),
        )
        .await["Id"],
        aaron["Id"]
    );

    // Delegated invite keeps its issuer across restart: revoking the manager blocks completion.
    let d_flow = value(
        s.http
            .post(format!("{base1}/auth/invite/start"))
            .json(&json!({"token":delegated["token"]})),
    )
    .await;
    expect(
        s.http
            .post(format!("{base1}/account/users"))
            .header("x-emby-token", &s.app.cfg.api_key)
            .json(&json!({"Username":"Manager","UserId":manager["Id"],"IsUserManager":false})),
        200,
    )
    .await;
    let (mut d_reg, _) = registration(&d_flow);
    d_reg["token"] = delegated["token"].clone();
    expect(
        s.http
            .post(format!("{base1}/auth/invite/finish"))
            .json(&d_reg),
        403,
    )
    .await;
    // Second restart: the redeemed invite cannot be replayed.
    let base2 = restart().await;
    expect(
        s.http
            .post(format!("{base2}/auth/invite/inspect"))
            .json(&json!({"token":kept["token"]})),
        404,
    )
    .await;
}

#[tokio::test]
async fn tv_password_is_exact_native_only_and_reports_use_and_playback() {
    let s = Site::new(json!({})).await;
    let issued = s
        .post("/account/passwords", json!({"device_label":"Peloton"}))
        .await;
    let pw = issued["Password"].as_str().unwrap();
    assert!(
        pw.len() == 11
            && pw.split('-').count() == 3
            && pw.split('-').all(|g| g.len() == 3
                && g.bytes()
                    .all(|b| b"abcdefghjkmnpqrstuvwxyz23456789".contains(&b)))
    );
    assert_eq!(issued["connected"], false);
    assert!(issued["last_used_at"].is_null() && issued["created_at"].is_string());
    let body = json!({"Username":"admin","Pw":pw});
    expect(s.public("POST", "/auth/password").json(&body), 404).await;
    let login = || {
        s.public("POST", "/Users/AuthenticateByName").header(
            "authorization",
            r#"MediaBrowser Client="Jellyfin Android", Device="Bike""#,
        )
    };
    let wrong_first = if pw.starts_with('x') { 'y' } else { 'x' };
    expect(
        login().json(&json!({"Username":"admin","Pw":format!("{wrong_first}{}",&pw[1..])})),
        401,
    )
    .await;
    if pw.bytes().any(|b| b.is_ascii_lowercase()) {
        expect(
            login().json(&json!({"Username":"admin","Pw":pw.to_ascii_uppercase()})),
            401,
        )
        .await;
    }
    expect(login().json(&json!({"Username":"other","Pw":pw})), 401).await;
    expect(s.public("GET", "/Users/Me").bearer_auth(pw), 401).await;
    let reply = expect(login().json(&body), 200).await;
    assert!(!reply.headers().contains_key("set-cookie"));
    let auth: V = reply.json().await.unwrap();
    let token = auth["AccessToken"].as_str().unwrap();
    expect(
        s.public("GET", "/Users/Me")
            .header("cookie", format!("session={token}")),
        401,
    )
    .await;
    expect(s.public("POST", "/auth/bootstrap").bearer_auth(token), 401).await;
    for path in ["/auth/passkey/register", "/account/invites"] {
        expect(s.public("POST", path).bearer_auth(token), 403).await;
    }
    let movie = s.movie().await;
    expect(
        s.public("POST", "/Sessions/Playing")
            .bearer_auth(token)
            .json(&json!({"ItemId":movie["Id"]})),
        204,
    )
    .await;
    let devices = s.get("/account/devices").await;
    let device = |id: &V| {
        devices
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == *id)
            .unwrap()
    };
    let cred = device(&issued["id"]);
    assert_eq!(cred["device_label"], "Peloton");
    assert_eq!(cred["connected"], true);
    assert!(cred["last_used_at"].is_string());
    let sessions = s.get("/Sessions").await;
    for d in [&sessions[0], device(&auth["SessionInfo"]["Id"])] {
        assert_eq!(d["app_name"], "Jellyfin Android");
        assert_eq!(d["device_name"], "Bike");
        assert_eq!(d["username"], "admin");
        assert_eq!(d["kind"], "app_password");
        assert_eq!(d["now_playing"], "The Film");
        assert!(d["last_active_at"].is_string());
    }
    for data in [
        devices.to_string(),
        sessions.to_string(),
        fs::read_to_string(&s.app.cfg.state).unwrap(),
    ] {
        assert!(!data.contains(pw) && !data.contains(token));
    }
}

#[tokio::test]
async fn preview_limits_are_private_and_admin_can_assign_a_profile() {
    let s = Site::new(json!({})).await;
    let user = s
        .post(
            "/account/users",
            json!({"Username":"house","MaxParentalRatingScore":10}),
        )
        .await;
    let member = browser(&s, &user["Id"]).await;
    let call = |method, path: &str| s.public(method, path).header("cookie", &member);
    let tv = value(s.public("POST", "/QuickConnect/Initiate").header(
        "authorization",
        r#"MediaBrowser Client="Neptune", Device="Apple TV", Version="3.1""#,
    ))
    .await;
    let second = value(s.public("POST", "/QuickConnect/Initiate")).await;
    let code = tv["Code"].as_str().unwrap();
    let path = format!("/account/quickconnect/{code}");
    let other = format!("/account/quickconnect/{}", second["Code"].as_str().unwrap());
    expect(s.public("GET", &path), 401).await;
    let preview = value(call("GET", &path)).await;
    assert_eq!(preview["Code"], code);
    assert_eq!(preview["DeviceName"], "Apple TV");
    assert_eq!(preview["AppName"], "Neptune");
    assert_eq!(preview["AppVersion"], "3.1");
    assert!(preview.get("Secret").is_none());
    let expiry =
        chrono::DateTime::parse_from_rfc3339(preview["ExpiresAt"].as_str().unwrap()).unwrap();
    assert!((295..=300).contains(&(expiry.to_utc() - chrono::Utc::now()).num_seconds()));
    for _ in 0..9 {
        expect(call("GET", "/account/quickconnect/invalid"), 404).await;
    }
    expect(call("GET", &other), 429).await;
    assert_eq!(s.get(&path).await, preview);
    assert_eq!(s.get(&other).await["Code"], second["Code"]);
    let approve = format!("/QuickConnect/Authorize?Code={code}");
    expect(call("POST", &approve).json(&json!({"user_id":ADMIN})), 403).await;
    expect(call("POST", &format!("{approve}&user_id={ADMIN}")), 403).await;
    expect(s.req("POST", &approve).json(&json!({"user_id":id()})), 404).await;
    let exchange = || {
        s.public("POST", "/Users/AuthenticateWithQuickConnect")
            .json(&tv)
    };
    expect(exchange(), 401).await;
    assert_eq!(s.post(&approve, json!({"user_id":user["Id"]})).await, true);
    expect(s.req("GET", &path), 404).await;
    let auth = value(exchange()).await;
    assert_eq!(auth["User"]["Name"], "house");
    let tv_req = |method, path: &str| {
        s.public(method, path)
            .bearer_auth(auth["AccessToken"].as_str().unwrap())
    };
    let movies = value(tv_req("GET", "/Items?IncludeItemTypes=Movie")).await;
    assert_eq!(movies["TotalRecordCount"], 1);
    assert_eq!(movies["Items"][0]["Name"], "The Film");
    let restricted = s.get("/Items?SearchTerm=Restricted").await;
    let blocked = restricted["Items"][0]["Id"].as_str().unwrap();
    expect(tv_req("GET", &format!("/Items/{blocked}")), 404).await;
    expect(
        tv_req("POST", &format!("/Items/{blocked}/PlaybackInfo")),
        404,
    )
    .await;
    expect(tv_req("GET", &format!("/Videos/{blocked}/stream")), 404).await;
    assert_eq!(auth["SessionInfo"]["kind"], "quick_connect");
    assert_eq!(auth["SessionInfo"]["device_name"], "Apple TV");
    assert_eq!(auth["SessionInfo"]["app_name"], "Neptune");
    assert_eq!(auth["SessionInfo"]["ApplicationVersion"], "3.1");
    expect(
        call("POST", "/QuickConnect/Authorize").json(&json!({"code":second["Code"]})),
        200,
    )
    .await;
    let second_login = value(
        s.public("POST", "/Users/AuthenticateWithQuickConnect")
            .json(&second),
    )
    .await;
    assert_eq!(second_login["User"]["Id"], user["Id"]);
}

#[tokio::test]
async fn quick_connect_limits_survive_reauthentication_and_profile_changes() {
    let s = Site::new(json!({})).await;
    let user = s.post("/account/users", json!({"Username":"Junior"})).await;
    let admin = json!(ADMIN);
    let login = || browser(&s, &admin);
    let first = login().await;
    let tv = value(s.public("POST", "/QuickConnect/Initiate")).await;
    let requests = |session: &String, code: &str| {
        [
            s.public("GET", &format!("/account/quickconnect/{code}"))
                .header("cookie", session),
            s.public("POST", "/QuickConnect/Authorize")
                .header("cookie", session)
                .json(&json!({"code":code,"user_id":user["Id"]})),
        ]
    };
    for _ in 0..10 {
        for req in requests(&first, "invalid") {
            expect(req, 404).await;
        }
    }
    let fresh = login().await;
    assert!(first != fresh);
    let code = tv["Code"].as_str().unwrap();
    for req in requests(&fresh, code) {
        expect(req, 429).await;
    }
    expect(
        s.req("POST", &format!("/QuickConnect/Authorize?Code={code}")),
        429,
    )
    .await;
    expect(
        s.public("POST", "/Users/AuthenticateWithQuickConnect")
            .json(&tv),
        401,
    )
    .await;
}

#[cfg(feature = "live-tv")]
#[tokio::test]
async fn revoking_password_disconnects_all_its_sessions_and_live_hls_immediately() {
    let s = tuner::live_site().await;
    let mint = || s.post("/account/passwords", json!({}));
    let pw = mint().await;
    let other = mint().await;
    let login = |credential: &V| {
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"admin","Pw":credential["Password"]}))
    };
    let owner = value(login(&pw)).await;
    let second = value(login(&pw)).await;
    let independent = value(login(&other)).await;
    let request = |session: &V, method, path: &str| {
        s.public(method, path)
            .bearer_auth(session["AccessToken"].as_str().unwrap())
    };
    let mut streams = vec![];
    for session in [&owner, &second] {
        assert_eq!(session["SessionInfo"]["app_password_id"], pw["id"]);
        let tuned = value(request(
            session,
            "POST",
            &format!("/Items/{}/PlaybackInfo", &hash("ts")[..32]),
        ))
        .await;
        let path = tuned["MediaSources"][0]["Path"].as_str().unwrap();
        let playlist = expect(request(session, "GET", path), 200)
            .await
            .text()
            .await
            .unwrap();
        let segment = playlist.lines().last().unwrap();
        expect(s.public("GET", segment), 200).await;
        streams.push((session, path.to_owned(), segment.to_owned()));
    }
    assert_eq!(s.get("/Sessions").await.as_array().unwrap().len(), 2);
    let remove = |id: &V| {
        s.req(
            "DELETE",
            &format!("/account/devices/{}", id.as_str().unwrap()),
        )
    };
    expect(remove(&pw["id"]), 204).await;
    for (session, path, segment) in streams {
        for url in [path, segment] {
            expect(request(session, "GET", &url), 401).await;
            expect(s.public("GET", &url), 401).await;
            expect(s.public("HEAD", &url), 401).await;
        }
        expect(request(session, "GET", "/Users/Me"), 401).await;
    }
    assert_eq!(s.get("/Sessions").await, json!([]));
    expect(login(&pw), 401).await;
    expect(request(&independent, "GET", "/Users/Me"), 200).await;
    let status = |devices: V| {
        devices
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == other["id"])
            .unwrap()
            .clone()
    };
    let another = value(login(&other)).await;
    expect(remove(&another["SessionInfo"]["Id"]), 204).await;
    let before = status(s.get("/account/devices").await);
    assert_eq!(before["connected"], true);
    expect(request(&independent, "POST", "/account/logout"), 204).await;
    let after = status(s.get("/account/devices").await);
    assert_eq!(after["connected"], false);
    assert_eq!(after["ever_connected"], true);
    assert_eq!(after["last_used_at"], before["last_used_at"]);
}

#[tokio::test]
async fn upgrade_keeps_passwords_and_linked_sessions_but_rejects_untraceable_tokens() {
    let s = Site::new(json!({})).await;
    let pw = s.post("/account/passwords", json!({})).await;
    let login = || {
        value(
            s.public("POST", "/Users/AuthenticateByName")
                .json(&json!({"Username":"admin","Pw":pw["Password"]})),
        )
    };
    let linked = login().await;
    let old = login().await;
    let legacy = login().await;
    let owner = |session: &V| hash(session["AccessToken"].as_str().unwrap());
    let mut state: V = serde_json::from_slice(&fs::read(&s.app.cfg.state).unwrap()).unwrap();
    for session in [&old, &legacy] {
        state["devices"][owner(session)]
            .as_object_mut()
            .unwrap()
            .remove("app_password_id");
    }
    state["devices"][owner(&legacy)]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    let path = s._dir.path().join("upgrade");
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    *s.app.db.lock().unwrap() = auth::Db::load(&path);
    let me = |session: &V| {
        s.public("GET", "/Users/Me")
            .bearer_auth(session["AccessToken"].as_str().unwrap())
    };
    expect(me(&old), 401).await;
    expect(me(&legacy), 401).await;
    expect(me(&linked), 200).await;
    let fresh = login().await;
    expect(
        s.req(
            "DELETE",
            &format!("/account/devices/{}", pw["id"].as_str().unwrap()),
        ),
        204,
    )
    .await;
    expect(me(&linked), 401).await;
    expect(me(&fresh), 401).await;
}

#[cfg(feature = "live-tv")]
#[tokio::test]
async fn logout_rejects_raw_password_and_revokes_only_the_authenticated_session_and_lease() {
    let s = tuner::live_site().await;
    let pw = s.post("/account/passwords", json!({})).await;
    let login = || {
        value(
            s.public("POST", "/Users/AuthenticateByName")
                .json(&json!({"Username":"admin","Pw":pw["Password"]})),
        )
    };
    let owner = login().await;
    let request = |method, path: &str| {
        s.public(method, path)
            .bearer_auth(owner["AccessToken"].as_str().unwrap())
    };
    let tuned = value(request(
        "POST",
        &format!("/Items/{}/PlaybackInfo", &hash("ts")[..32]),
    ))
    .await;
    let playlist = tuned["MediaSources"][0]["Path"].as_str().unwrap();
    let manifest = expect(request("GET", playlist), 200)
        .await
        .text()
        .await
        .unwrap();
    let segment = manifest.lines().last().unwrap();
    let logout = "/account/logout";
    let before = fs::read(&s.app.cfg.state).unwrap();
    expect(
        s.public("POST", logout)
            .bearer_auth(pw["Password"].as_str().unwrap()),
        401,
    )
    .await;
    expect(s.public("POST", logout), 401).await;
    expect(s.req("POST", logout), 401).await;
    assert!(fs::read(&s.app.cfg.state).unwrap() == before);
    for url in [playlist, segment] {
        expect(request("GET", url), 200).await;
        expect(s.public("GET", url), 200).await;
    }
    let sibling = login().await;
    expect(request("POST", logout), 204).await;
    expect(request("POST", logout), 401).await;
    expect(request("GET", "/Users/Me"), 401).await;
    for url in [playlist, segment] {
        expect(request("GET", url), 401).await;
        expect(s.public("GET", url), 401).await;
        expect(s.public("HEAD", url), 401).await;
    }
    assert_eq!(s.get("/Sessions").await, json!([]));
    expect(
        s.public("GET", "/Users/Me")
            .bearer_auth(sibling["AccessToken"].as_str().unwrap()),
        200,
    )
    .await;
    login().await;
}

#[tokio::test]
async fn inactive_oidc_rejects_persisted_sessions_without_losing_local_access() {
    let s = Site::new(json!({"oidc":null})).await;
    let token = id();
    let mut state = serde_json::to_value(&*s.app.db.lock().unwrap()).unwrap();
    state["devices"][hash(&token)] = json!({
        "uid": ADMIN, "app": false, "id": id(), "label":"Browser", "kind":"oidc_web",
        "last_used_at": chrono::Utc::now()
    });
    fs::write(&s.app.cfg.state, serde_json::to_vec(&state).unwrap()).unwrap();
    *s.app.db.lock().unwrap() = auth::Db::load(&s.app.cfg.state);
    expect(
        s.public("GET", "/Users/Me")
            .header("cookie", format!("__Host-session={token}")),
        401,
    )
    .await;
    expect(s.public("GET", "/Users/Me").bearer_auth(token), 401).await;
    expect(s.req("GET", "/Users/Me"), 200).await;
}

#[tokio::test]
async fn native_passkeys_discoverable_login_and_well_known_app_links() {
    use p256::ecdsa::{Signature, signature::Signer};
    // Without app IDs configured, both .well-known files return 404 and public info flags are false.
    let plain = Site::new(json!({})).await;
    expect(
        plain.public("GET", "/.well-known/apple-app-site-association"),
        404,
    )
    .await;
    expect(plain.public("GET", "/.well-known/assetlinks.json"), 404).await;
    let plain_info = value(plain.public("GET", "/System/Info/Public")).await;
    assert_eq!(plain_info["NativePasskeyApple"], false);
    assert_eq!(plain_info["NativePasskeyAndroid"], false);

    // With Apple & Android app IDs configured, .well-known files serve valid JSON and Android origin is allowed.
    let fp = "11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00";
    let fp_bytes: [u8; 32] = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE,
        0xFF, 0x00,
    ];
    let android_origin = format!("android:apk-key-hash:{}", B64.encode(fp_bytes));
    let s = Site::new(json!({
        "apple_app_ids": ["TEAM123456.io.github.isolson.corrosion"],
        "android_apps": [{
            "package_name": "io.github.isolson.corrosion.tv",
            "sha256_cert_fingerprints": [fp]
        }]
    }))
    .await;
    let info = value(s.public("GET", "/System/Info/Public")).await;
    assert_eq!(info["NativePasskeyApple"], true);
    assert_eq!(info["NativePasskeyAndroid"], true);
    let aasa = value(s.public("GET", "/.well-known/apple-app-site-association")).await;
    assert_eq!(
        aasa["webcredentials"]["apps"],
        json!(["TEAM123456.io.github.isolson.corrosion"])
    );
    let links = value(s.public("GET", "/.well-known/assetlinks.json")).await;
    assert_eq!(
        links[0]["target"]["package_name"],
        "io.github.isolson.corrosion.tv"
    );
    assert_eq!(links[0]["target"]["sha256_cert_fingerprints"][0], fp);

    // Register an admin passkey (preferring discoverable credentials), then complete a discoverable
    // native login using the Android origin and verify no browser session cookie is emitted.
    let flow = s.post("/auth/passkey/register", json!({})).await;
    assert_eq!(
        flow["options"]["publicKey"]["authenticatorSelection"]["residentKey"],
        "preferred"
    );
    let (reg, key) = registration(&flow);
    let raw = reg["credential"]["id"].as_str().unwrap();
    expect(s.req("POST", "/auth/passkey/finish").json(&reg), 204).await;

    let disc = value(s.public("POST", "/auth/passkey/login").json(&json!({}))).await;
    assert!(disc["options"]["publicKey"]["challenge"].is_string());
    let challenge = disc["options"]["publicKey"]["challenge"].as_str().unwrap();
    let client_json = json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": android_origin,
        "crossOrigin": false
    })
    .to_string();
    let mut auth_data = Sha256::digest("tv.example.com").to_vec();
    auth_data.push(5); // UP + UV
    auth_data.extend(1u32.to_be_bytes());
    let sig: Signature =
        key.sign(&[auth_data.clone(), Sha256::digest(&client_json).to_vec()].concat());
    let user_uuid = Uuid::parse_str(&hash(ADMIN)[..32]).unwrap();
    let mut payload = credential(
        raw,
        &disc,
        json!({
            "authenticatorData": B64.encode(&auth_data),
            "clientDataJSON": B64.encode(&client_json),
            "signature": B64.encode(sig.to_der().as_bytes()),
            "userHandle": B64.encode(user_uuid.as_bytes())
        }),
    );
    payload["native"] = json!(true);
    let native_resp = s
        .public("POST", "/auth/passkey/finish")
        .header(
            "authorization",
            r#"MediaBrowser Client="Corrosion Android TV", Device="Pixel", DeviceId="p1", Version="0.1.0""#,
        )
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(native_resp.status(), 200);
    assert!(
        native_resp.headers().get("set-cookie").is_none(),
        "native passkey finish must not set a browser cookie"
    );
    let auth_res: V = native_resp.json().await.unwrap();
    let token = auth_res["AccessToken"].as_str().unwrap();
    assert_eq!(auth_res["User"]["Name"], "admin");
    assert_eq!(auth_res["SessionInfo"]["kind"], "passkey_native");
    let me = value(
        s.public("GET", "/Users/Me").header(
            "authorization",
            format!(
                r#"MediaBrowser Client="Corrosion Android TV", Device="Pixel", DeviceId="p1", Version="0.1.0", Token="{token}""#
            ),
        ),
    )
    .await;
    assert_eq!(me["Name"], "admin");

    // Existing username-based login still works for both browser and native callers.
    let named = value(
        s.public("POST", "/auth/passkey/login")
            .json(&json!({"Username": "admin"})),
    )
    .await;
    let named_client = client_data("get", &named);
    let mut named_auth_data = Sha256::digest("tv.example.com").to_vec();
    named_auth_data.push(5); // UP + UV
    named_auth_data.extend(2u32.to_be_bytes());
    let named_sig: Signature = key.sign(
        &[
            named_auth_data.clone(),
            Sha256::digest(&named_client).to_vec(),
        ]
        .concat(),
    );
    let mut named_payload = credential(
        raw,
        &named,
        json!({
            "authenticatorData": B64.encode(&named_auth_data),
            "clientDataJSON": B64.encode(&named_client),
            "signature": B64.encode(named_sig.to_der().as_bytes())
        }),
    );
    named_payload["native"] = json!(true);
    let named_resp = s
        .public("POST", "/auth/passkey/finish")
        .json(&named_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(named_resp.status(), 200);
    assert!(named_resp.headers().get("set-cookie").is_none());
    let named_auth: V = named_resp.json().await.unwrap();
    assert!(named_auth["AccessToken"].as_str().is_some());
}

#[test]
fn invalid_passkey_association_config_is_rejected() {
    let valid_fp = "00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF";
    let invalid_cases = [
        json!({"apple_app_ids": [""]}),
        json!({"apple_app_ids": ["no-dot"]}),
        json!({"apple_app_ids": ["TEAM123456.single"]}),
        json!({"apple_app_ids": ["short.io.example.app"]}),
        json!({"apple_app_ids": ["TEAM123456.io..app"]}),
        json!({"apple_app_ids": ["TEAM123456.io.bad_bundle"]}),
        json!({"apple_app_ids": ["TEAM123456.with space"]}),
        json!({"android_apps": [{"package_name": "", "sha256_cert_fingerprints": [valid_fp]}]}),
        json!({"android_apps": [{"package_name": "nodot", "sha256_cert_fingerprints": [valid_fp]}]}),
        json!({"android_apps": [{"package_name": "io.1bad.app", "sha256_cert_fingerprints": [valid_fp]}]}),
        json!({"android_apps": [{"package_name": "io._bad.app", "sha256_cert_fingerprints": [valid_fp]}]}),
        json!({"android_apps": [{"package_name": "io.example.app", "sha256_cert_fingerprints": []}]}),
        json!({"android_apps": [{"package_name": "io.example.app", "sha256_cert_fingerprints": ["not-hex"]}]}),
        // Arbitrarily placed colons must be rejected even if stripping them yields 64 hex chars.
        json!({"android_apps": [{"package_name": "io.example.app", "sha256_cert_fingerprints": ["0:0112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF"]}]}),
        // 64 bytes of non-ASCII UTF-8 must fail cleanly without panicking on byte slicing.
        json!({"android_apps": [{"package_name": "io.example.app", "sha256_cert_fingerprints": ["é".repeat(32)]}]}),
    ];
    for case in invalid_cases {
        let bytes = serde_json::to_vec(&case).unwrap();
        assert!(
            parse_config(&bytes).is_err(),
            "expected config rejection for {case}"
        );
    }
}

#[tokio::test]
async fn admin_can_grant_and_revoke_administrator_access() {
    let s = Site::new(json!({})).await;
    let alice = s.post("/account/users", json!({"Username":"Alice"})).await;
    let bob = s.post("/account/users", json!({"Username":"Bob"})).await;
    let alice_id = alice["Id"].as_str().unwrap();
    let bob_id = bob["Id"].as_str().unwrap();
    assert_eq!(alice["Policy"]["IsAdministrator"], false);

    let alice_cookie = browser(&s, &alice["Id"]).await;
    let as_alice = |method: &str, path: &str| {
        s.public(method, path)
            .header("cookie", &alice_cookie)
            .header("origin", &s.app.cfg.origin)
    };

    // Non-admin cannot access admin endpoints or promote anyone.
    expect(as_alice("GET", "/account/users"), 403).await;
    expect(
        as_alice("POST", &format!("/account/users/{bob_id}/admin")).json(&json!({"admin":true})),
        403,
    )
    .await;

    // Grant admin to Alice.
    let promoted = s
        .post(
            &format!("/account/users/{alice_id}/admin"),
            json!({"admin":true}),
        )
        .await;
    assert_eq!(promoted["Policy"]["IsAdministrator"], true);

    // Promoted admin can list users, mint invites, and promote/demote another user.
    assert_eq!(
        value(as_alice("GET", "/Users/Me")).await["Policy"]["IsAdministrator"],
        true
    );
    expect(as_alice("GET", "/account/users"), 200).await;
    expect(
        as_alice("POST", "/account/invites").json(&json!({"user_id":bob_id})),
        200,
    )
    .await;
    expect(
        as_alice("POST", &format!("/account/users/{bob_id}/admin")).json(&json!({"admin":true})),
        200,
    )
    .await;
    expect(
        as_alice("POST", &format!("/account/users/{bob_id}/admin")).json(&json!({"admin":false})),
        200,
    )
    .await;

    // Cannot demote self, cannot demote or delete the primary admin, cannot delete self.
    expect(
        as_alice("POST", &format!("/account/users/{alice_id}/admin")).json(&json!({"admin":false})),
        403,
    )
    .await;
    expect(
        as_alice("POST", &format!("/account/users/{ADMIN}/admin")).json(&json!({"admin":false})),
        403,
    )
    .await;
    expect(as_alice("DELETE", &format!("/account/users/{ADMIN}")), 403).await;
    expect(
        as_alice("DELETE", &format!("/account/users/{alice_id}")),
        403,
    )
    .await;

    // Revoke admin from Alice: admin access ends immediately.
    let demoted = s
        .post(
            &format!("/account/users/{alice_id}/admin"),
            json!({"admin":false}),
        )
        .await;
    assert_eq!(demoted["Policy"]["IsAdministrator"], false);
    expect(as_alice("GET", "/account/users"), 403).await;
    expect(
        as_alice("POST", "/account/invites").json(&json!({"user_id":bob_id})),
        403,
    )
    .await;
}

#[tokio::test]
async fn manager_can_manage_only_standard_users() {
    let s = Site::new(json!({})).await;
    let manager = s
        .post(
            "/account/users",
            json!({"Username":"Manager","IsUserManager":true}),
        )
        .await;
    let cookie = browser(&s, &manager["Id"]).await;
    let req = |method: &str, path: &str| {
        s.public(method, path)
            .header("cookie", &cookie)
            .header("origin", &s.app.cfg.origin)
    };
    expect(req("GET", "/account/users"), 200).await;
    expect(req("GET", "/Sessions"), 403).await;
    let create = |body: V| req("POST", "/account/users").json(&body);
    let user = value(create(
        json!({"Username":"Viewer","EnableLiveTvAccess":false}),
    ))
    .await;
    assert_eq!(user["Policy"]["LiveTvBlocked"], true);
    for b in [
        json!({"Username":"admin","EnableLiveTvAccess":false}),
        json!({"Username":"Manager","IsAdministrator":true}),
        json!({"Username":"Viewer","IsUserManager":true}),
    ] {
        expect(create(b), 403).await;
    }
    expect(
        req("POST", "/account/invites").json(&json!({"UserId":ADMIN})),
        403,
    )
    .await;
    expect(
        req("POST", "/account/invites").json(&json!({"UserId":user["Id"]})),
        200,
    )
    .await;
    expect(
        req(
            "DELETE",
            &format!("/account/users/{}", user["Id"].as_str().unwrap()),
        ),
        204,
    )
    .await;
}

#[cfg(feature = "oidc")]
#[tokio::test]
async fn oidc_rejects_unknown_subpaths_and_invalid_callbacks_before_discovery() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let hits = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(Mutex::new(String::new()));
    let mock = Router::new().fallback({
        let hits = hits.clone();
        let provider = provider.clone();
        move |req: Request| {
            let hits = hits.clone();
            let iss = provider.lock().unwrap().clone();
            async move {
                if req.uri().path() == "/.well-known/openid-configuration" {
                    hits.fetch_add(1, SeqCst);
                    ok(json!({
                        "issuer": iss,
                        "authorization_endpoint": format!("{iss}/authorize"),
                        "token_endpoint": format!("{iss}/token"),
                        "jwks_uri": format!("{iss}/keys"),
                        "response_types_supported": ["code"],
                        "subject_types_supported": ["public"],
                        "id_token_signing_alg_values_supported": ["RS256"]
                    }))
                } else {
                    Err(MISS)
                }
            }
        }
    });
    let issuer = serve(mock).await;
    *provider.lock().unwrap() = issuer.clone();
    let s = Site::new(
        json!({"oidc":{"issuer":issuer,"client_id":"local","subjects":{"member":"admin"}}}),
    )
    .await;
    // Unknown OIDC subpaths return 404 without contacting the IdP.
    expect(s.public("GET", "/auth/oidc/unknown"), 404).await;
    expect(s.public("GET", "/auth/oidc/callback/extra"), 404).await;
    assert_eq!(hits.load(SeqCst), 0);

    // Invalid or forged callback states fail locally before IdP discovery.
    for req in [
        s.public("GET", "/auth/oidc/callback"),
        s.public("GET", "/auth/oidc/callback?state=bogus"),
        s.public("GET", "/auth/oidc/callback?state=bogus")
            .header("cookie", "__Host-oidc=bogus"),
    ] {
        expect(req, 401).await;
    }
    assert_eq!(hits.load(SeqCst), 0);

    // OIDC callback endpoint is rate-limited per client IP.
    let cb = |ip: &str| {
        s.public("GET", "/auth/oidc/callback?state=bogus")
            .header("x-corrosion-public", "1")
            .header("x-real-ip", ip)
    };
    for _ in 0..60 {
        expect(cb("198.51.100.10"), 401).await;
    }
    expect(cb("198.51.100.10"), 429).await;
    expect(cb("198.51.100.11"), 401).await;
    assert_eq!(hits.load(SeqCst), 0);
}

#[cfg(feature = "oidc")]
#[tokio::test]
async fn oidc_uses_host_prefixed_cookie_on_https_and_clears_after_callback() {
    use rsa::{Generate, PrivateKey, traits::PublicKeyParts};
    let key = PrivateKey::generate();
    let jwks = json!({
        "keys": [{"kty": "RSA", "kid": "test", "use": "sig", "alg": "RS256",
        "n": B64.encode(key.n_bytes()), "e": B64.encode(key.e_bytes())}]
    });
    let provider = Arc::new(Mutex::new(String::new()));
    let expected = Arc::new(Mutex::new((String::new(), String::new())));
    let mock = Router::new().fallback({
        let expected = expected.clone();
        let provider = provider.clone();
        let key = Arc::new(key);
        move |req: Request| {
            let iss = provider.lock().unwrap().clone();
            let expected = expected.clone();
            let key = key.clone();
            let jwks = jwks.clone();
            async move {
                match req.uri().path() {
                    "/.well-known/openid-configuration" => ok(json!({
                        "issuer": iss,
                        "authorization_endpoint": format!("{iss}/authorize"),
                        "token_endpoint": format!("{iss}/token"),
                        "jwks_uri": format!("{iss}/keys"),
                        "response_types_supported": ["code"],
                        "subject_types_supported": ["public"],
                        "id_token_signing_alg_values_supported": ["RS256"]
                    })),
                    "/keys" => ok(jwks),
                    "/token" => {
                        let body = axum::body::to_bytes(req.into_body(), 4096).await.unwrap();
                        let q = url::form_urlencoded::parse(&body)
                            .into_owned()
                            .collect::<Map<_, _>>();
                        let (nonce, challenge) = expected.lock().unwrap().clone();
                        if B64.encode(Sha256::digest(&q["code_verifier"])) != challenge {
                            return Err(BAD);
                        }
                        let now = chrono::Utc::now().timestamp();
                        let claims = json!({"iss":iss,"aud":"local","sub":"member","nonce":nonce,"iat":now,"exp":now+60});
                        let header = B64.encode(json!({"alg":"RS256","kid":"test"}).to_string());
                        let data = format!("{header}.{}", B64.encode(claims.to_string()));
                        let sig = key
                            .pkcs1v15_sign::<rsa::sha2::Sha256>(data.as_bytes())
                            .unwrap();
                        ok(json!({
                            "token_type": "Bearer",
                            "access_token": id(),
                            "id_token": format!("{data}.{}", B64.encode(sig))
                        }))
                    }
                    _ => Err(MISS),
                }
            }
        }
    });
    let issuer = serve(mock).await;
    *provider.lock().unwrap() = issuer.clone();

    // HTTPS origin uses __Host-oidc with Secure + Max-Age=300 and clears it after callback.
    let s = Site::new(json!({
        "origin": "https://tv.example.com",
        "oidc": {"issuer": issuer, "client_id": "local", "subjects": {"member": "admin"}}
    }))
    .await;
    let start = expect(s.public("GET", "/auth/oidc"), 303).await;
    let set_cookie = start.headers()["set-cookie"].to_str().unwrap();
    assert!(set_cookie.starts_with("__Host-oidc="), "{set_cookie}");
    assert!(set_cookie.contains("; Secure"));
    assert!(set_cookie.contains("; Max-Age=300"));
    let url = url::Url::parse(start.headers()["location"].to_str().unwrap()).unwrap();
    let params = url.query_pairs().into_owned().collect::<Map<_, _>>();
    *expected.lock().unwrap() = (params["nonce"].clone(), params["code_challenge"].clone());
    let cb = expect(
        s.public(
            "GET",
            &format!("/auth/oidc/callback?code=ok&state={}", params["state"]),
        )
        .header("cookie", set_cookie.split(';').next().unwrap()),
        303,
    )
    .await;
    let cookies: Vec<&str> = cb
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert!(cookies.iter().any(|c| c.starts_with("__Host-session=")));
    assert!(
        cookies
            .iter()
            .any(|c| c.starts_with("__Host-oidc=;") && c.contains("Max-Age=0")),
        "{cookies:?}"
    );

    // Plain HTTP origin uses unprefixed oidc cookie without Secure.
    let http_site = Site::new(json!({
        "origin": "http://localhost:8096",
        "oidc": {"issuer": issuer, "client_id": "local", "subjects": {"member": "admin"}}
    }))
    .await;
    let http_start = expect(http_site.public("GET", "/auth/oidc"), 303).await;
    let http_cookie = http_start.headers()["set-cookie"].to_str().unwrap();
    assert!(http_cookie.starts_with("oidc="), "{http_cookie}");
    assert!(!http_cookie.contains("; Secure"));
    assert!(http_cookie.contains("; Max-Age=300"));
}

#[tokio::test]
async fn password_login_is_rate_limited_per_client_ip() {
    let s = Site::new(json!({})).await;
    let user = s.post("/account/users", json!({"Username": "Alice"})).await;
    let pw = s
        .post("/account/passwords", json!({"UserId": user["Id"]}))
        .await;
    let attempt = |ip: &str, pass: &str| {
        s.public("POST", "/Users/AuthenticateByName")
            .header("x-corrosion-public", "1")
            .header("x-real-ip", ip)
            .json(&json!({"Username": "Alice", "Pw": pass}))
    };
    for _ in 0..15 {
        expect(attempt("198.51.100.20", "wrong-pass-word"), 401).await;
    }
    expect(
        attempt("198.51.100.20", pw["Password"].as_str().unwrap()),
        429,
    )
    .await;
    // A different client IP is unaffected and can still sign in.
    let ok = value(attempt("198.51.100.21", pw["Password"].as_str().unwrap())).await;
    assert_eq!(ok["User"]["Name"], "Alice");
}
