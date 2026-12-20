use super::identity::browser;
use super::*;

fn names(v: &V) -> Vec<&str> {
    v["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["Name"].as_str().unwrap())
        .collect()
}

// 1,000 users plus the admin and three ranking probes.
async fn crowded() -> Site {
    let s = Site::new(json!({})).await;
    let mut db = s.app.db.lock().unwrap();
    for n in (0..1000)
        .map(|i| format!("user-{i:04}"))
        .chain(["742", "742 Fan", "Ann"].map(String::from))
    {
        db.users.insert(id(), auth::User::named(&n));
    }
    drop(db);
    s
}

#[tokio::test]
async fn admin_lookup_ranks_pages_and_clamps_at_one_thousand_users() {
    let s = crowded().await;
    let account = s.get("/account").await;
    assert_eq!(account["UsersTotal"], 1004);
    let users = account["Users"].as_array().unwrap();
    assert_eq!(users.len(), 25);
    assert!(users.iter().any(|u| u["Id"] == ADMIN));
    // The caller stays listed even when 25 other names sort ahead of it.
    s.app.db.lock().unwrap().users.get_mut(ADMIN).unwrap().name = "zz-admin".into();
    let account = s.get("/account").await;
    let users = account["Users"].as_array().unwrap();
    assert_eq!(users.len(), 25);
    assert_eq!(users[24]["Id"], ADMIN);
    assert_eq!(users[0]["Name"], "742");
    assert_eq!(account["User"]["Id"], ADMIN);

    let exact = s.get("/account/users?q=user-0742&limit=20").await;
    assert_eq!(exact["Total"], 1);
    assert_eq!(names(&exact), ["user-0742"]);
    assert_eq!(
        names(&s.get("/account/users?q=%20USER-0742%20").await),
        ["user-0742"]
    );
    // Exact, then prefix, then substring.
    let ranked = s.get("/account/users?q=742").await;
    assert_eq!(ranked["Total"], 3);
    assert_eq!(names(&ranked), ["742", "742 Fan", "user-0742"]);
    let prefix = s.get("/account/users?q=an").await;
    assert_eq!(names(&prefix)[0], "Ann");
    assert_eq!(names(&prefix)[1], "742 Fan");

    let all = s.get("/account/users").await;
    assert_eq!(all["Total"], 1004);
    assert_eq!(names(&all).len(), 20);
    assert_eq!(names(&all)[..4], ["742", "742 Fan", "Ann", "user-0000"]);
    assert_eq!(names(&s.get("/account/users?limit=0").await).len(), 1);
    assert_eq!(names(&s.get("/account/users?limit=500").await).len(), 100);
    assert_eq!(names(&s.get("/account/users?limit=junk").await).len(), 20);
    let first = s.get("/account/users?limit=40").await;
    let page = s.get("/account/users?limit=20&offset=20").await;
    assert_eq!(names(&page), names(&first)[20..]);
    let tail = s.get("/account/users?limit=100&offset=1000").await;
    assert_eq!(
        names(&tail),
        ["user-0997", "user-0998", "user-0999", "zz-admin"]
    );
    assert_eq!(names(&s.get("/account/users?offset=5000").await).len(), 0);
    // A huge query is cut to 128 bytes on a character boundary.
    let long = "%C3%A9".repeat(2000);
    assert_eq!(s.get(&format!("/account/users?q={long}")).await["Total"], 0);
    // 60 three-byte euro signs: byte 128 falls inside a character.
    let euros = "%E2%82%AC".repeat(60);
    assert_eq!(
        s.get(&format!("/account/users?q={euros}")).await["Total"],
        0
    );
}

#[tokio::test]
async fn only_admins_look_up_users_devices_or_approve_for_others() {
    let s = crowded().await;
    let member = s.post("/account/users", json!({"Username":"house"})).await;
    let cookie = browser(&s, &member["Id"]).await;
    let call = |method, path: &str| s.public(method, path).header("cookie", &cookie);
    expect(call("GET", "/account/users"), 403).await;
    expect(call("GET", "/account/users?q=user"), 403).await;
    expect(s.public("GET", "/account/users"), 401).await;
    let own = value(call("GET", "/account")).await;
    assert_eq!(own["UsersTotal"], 1);
    assert_eq!(own["Users"].as_array().unwrap().len(), 1);
    // A native app token of the admin is not a browser session.
    let pw = s.post("/account/passwords", json!({"Label":"TV"})).await;
    let app = value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"admin","Pw":pw["Password"]})),
    )
    .await;
    let token = app["AccessToken"].as_str().unwrap();
    expect(s.public("GET", "/account/users").bearer_auth(token), 403).await;

    value(call("POST", "/account/passwords").json(&json!({"Label":"Den"}))).await;
    let mine = value(call("GET", "/account/devices?all=1")).await;
    let mine = mine.as_array().unwrap();
    assert!(!mine.is_empty());
    assert!(mine.iter().all(|d| d["UserId"] == member["Id"]));
    let every = s.get("/account/devices?all=1").await;
    let every = every.as_array().unwrap();
    assert!(every.iter().any(|d| d["UserId"] == ADMIN));
    assert!(every.iter().any(|d| d["UserId"] == member["Id"]));

    let target = s.get("/account/users?q=user-0742").await["Items"][0]["Id"].clone();
    let tv = value(s.public("POST", "/QuickConnect/Initiate")).await;
    let approve = format!(
        "/QuickConnect/Authorize?Code={}",
        tv["Code"].as_str().unwrap()
    );
    expect(call("POST", &approve).json(&json!({"user_id":target})), 403).await;
    expect(
        call("POST", "/account/passwords").json(&json!({"Label":"x","user_id":target})),
        403,
    )
    .await;
    assert_eq!(s.post(&approve, json!({"user_id":target})).await, true);
    let login = value(
        s.public("POST", "/Users/AuthenticateWithQuickConnect")
            .json(&tv),
    )
    .await;
    assert_eq!(login["User"]["Id"], target);
    assert_eq!(login["User"]["Name"], "user-0742");
}
