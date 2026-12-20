use super::identity::registration;
use super::*;

fn mint(s: &Site) -> RequestBuilder {
    s.req("POST", "/auth/setup-code")
}
async fn code(s: &Site) -> String {
    let v = value(mint(s)).await;
    assert_eq!(v["expires_in"], 86400);
    assert_eq!(v["url"], "/#setup");
    v["code"].as_str().unwrap().to_owned()
}
fn start(s: &Site, code: &str) -> RequestBuilder {
    s.public("POST", "/auth/setup/start")
        .json(&json!({ "code": code }))
}
async fn active(s: &Site) -> (V, V) {
    let v = value(s.public("GET", "/System/Info/Public")).await;
    (
        v["SetupCodeActive"].clone(),
        v["BootstrapAvailable"].clone(),
    )
}

#[tokio::test]
async fn setup_code_is_loopback_admin_only_and_closes_after_a_passkey() {
    let s = Site::new(json!({})).await;
    assert_eq!(active(&s).await.0, false);
    expect(mint(&s).header("x-corrosion-public", "1"), 401).await;
    expect(s.public("POST", "/auth/setup-code"), 401).await;
    let code = code(&s).await;
    let shape = code.split('-').collect::<Vec<_>>();
    assert!(shape.len() == 2 && shape.iter().all(|p| p.len() == 5));
    assert!(
        code.bytes()
            .all(|c| c == b'-' || b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&c))
    );
    assert_eq!(active(&s).await.0, true);
    let state = fs::read_to_string(&s.app.cfg.state).unwrap();
    assert!(!state.contains(&code) && !state.contains(&code.replace('-', "")));
    assert!(state.contains(&hash(&code.replace('-', ""))));
    // A passkey from any path closes setup for good.
    let flow = value(s.req("POST", "/auth/passkey/register")).await;
    let (reg, _) = registration(&flow);
    expect(s.req("POST", "/auth/passkey/finish").json(&reg), 204).await;
    assert!(s.app.db.lock().unwrap().setup_code.is_none());
    assert_eq!(active(&s).await, (json!(false), json!(false)));
    expect(mint(&s), 403).await;
    expect(start(&s, &code), 404).await;
}

#[tokio::test]
async fn setup_code_normalizes_input_and_burns_after_five_misses() {
    let s = Site::new(json!({})).await;
    let code = code(&s).await;
    let plain = code.replace('-', "");
    let spaced = format!(" {} {} ", &plain[..5], &plain[5..]).to_lowercase();
    for form in [code.to_lowercase(), plain.to_lowercase(), spaced] {
        let flow = value(start(&s, &form)).await;
        assert_eq!(flow["challenge_id"], flow["flow"]);
        assert!(flow["options"]["publicKey"]["challenge"].is_string());
    }
    let wrong = if plain.starts_with('A') {
        "BBBBB-BBBBB"
    } else {
        "AAAAA-AAAAA"
    };
    for _ in 0..4 {
        expect(start(&s, wrong), 401).await;
    }
    assert_eq!(active(&s).await.0, true);
    expect(start(&s, wrong), 401).await;
    assert!(s.app.db.lock().unwrap().setup_code.is_none());
    assert!(
        !fs::read_to_string(&s.app.cfg.state)
            .unwrap()
            .contains("setup_code")
    );
    assert_eq!(active(&s).await.0, false);
    expect(start(&s, &code), 404).await;
}

#[tokio::test]
async fn expired_setup_code_is_not_found() {
    let s = Site::new(json!({})).await;
    let code = code(&s).await;
    s.app
        .db
        .lock()
        .unwrap()
        .setup_code
        .as_mut()
        .unwrap()
        .expires_at -= 24 * 3600 + 1;
    assert_eq!(active(&s).await.0, false);
    expect(start(&s, &code), 404).await;
}

#[tokio::test]
async fn setup_finish_registers_the_admin_and_ends_setup() {
    let s = Site::new(json!({})).await;
    let code = code(&s).await;
    assert_eq!(active(&s).await, (json!(true), json!(true)));
    let flow = value(start(&s, &code)).await;
    let (mut reg, _) = registration(&flow);
    let id = reg.as_object_mut().unwrap().remove("flow").unwrap();
    reg["challenge_id"] = id;
    let res = expect(s.public("POST", "/auth/setup/finish").json(&reg), 204).await;
    let set = res.headers()["set-cookie"].to_str().unwrap();
    assert!(set.starts_with("__Host-session=") && set.contains("Secure"));
    let cookie = set.split(';').next().unwrap();
    let me = value(s.public("GET", "/Users/Me").header("cookie", cookie)).await;
    assert_eq!(me["Id"], ADMIN);
    assert!(s.app.db.lock().unwrap().setup_code.is_none());
    assert_eq!(active(&s).await, (json!(false), json!(false)));
    expect(s.public("POST", "/auth/setup/finish").json(&reg), 404).await;
    expect(start(&s, &code), 404).await;
    expect(mint(&s), 403).await;
    expect(s.req("POST", "/auth/bootstrap"), 403).await;
}

// The CLI path. Integration tests cannot give the admin a passkey.
#[tokio::test]
async fn cli_setup_code_refuses_once_the_admin_has_a_passkey() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = port.local_addr().unwrap().to_string();
    drop(port);
    let s = Site::new(json!({ "listen": listen })).await;
    assert_eq!(crate::setup_code(s.app.clone()), 0);
    assert!(s.app.db.lock().unwrap().setup_code.is_some());
    let flow = value(s.req("POST", "/auth/passkey/register")).await;
    let (reg, _) = registration(&flow);
    expect(s.req("POST", "/auth/passkey/finish").json(&reg), 204).await;
    assert_eq!(crate::setup_code(s.app.clone()), 1);
    assert!(s.app.db.lock().unwrap().setup_code.is_none());
    assert!(
        !fs::read_to_string(&s.app.cfg.state)
            .unwrap()
            .contains("setup_code")
    );
}

// A leaked old code cannot finish once the admin mints a new one.
#[tokio::test]
async fn new_setup_code_ends_ceremonies_started_with_the_old_one() {
    let s = Site::new(json!({})).await;
    let old = code(&s).await;
    let flow = value(start(&s, &old)).await;
    let fresh = code(&s).await;
    let finish = |flow: &V| {
        let (reg, _) = registration(flow);
        s.public("POST", "/auth/setup/finish").json(&reg)
    };
    expect(finish(&flow), 404).await;
    assert!(s.app.db.lock().unwrap().setup_open());
    expect(start(&s, &old), 401).await;
    let flow = value(start(&s, &fresh)).await;
    expect(finish(&flow), 204).await;
    assert_eq!(active(&s).await.0, false);
}
