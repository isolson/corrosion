#![cfg(feature = "jellyfin-import")]
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
#[test]
fn documented_cli_import_reports_unmatched_files_and_preserves_caps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let config = path.join("config");
    let state = path.join("state");
    let db = path.join("jellyfin.db");
    let api_key = uuid::Uuid::new_v4().to_string();
    fs::write(
        &config,
        json!({"state":state,"api_key":api_key,"movies":[path]}).to_string(),
    )
    .unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE Users(Id,Username,MaxParentalRatingScore);
 CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite, PRIMARY KEY(UserId,ItemId,CustomDataKey));
 CREATE TABLE BaseItems(Id,Path,Type);
 INSERT INTO Users VALUES(1,'Viewer',13);
 INSERT INTO UserData VALUES(1,2,'',0,10,0),(1,2,'edition',1,0,1);
 INSERT INTO BaseItems VALUES(2,'missing','Episode');",
    )
    .unwrap();
    drop(c);
    fs::copy("tests/fixtures/dual.mkv", path.join("Film.mkv")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_corrosion"))
        .arg(config)
        .arg("import")
        .arg(db)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"users":1,"matched":0,"skipped":1,"skipped_disabled":0,
            "live_tv_restricted":0,"folder_restricted":0,"preference_restricted":0,
            "meta_items":0,"artwork_copied":0,"artwork_missing":0})
    );
    let store: Value = serde_json::from_slice(&fs::read(state).unwrap()).unwrap();
    assert!(
        store["users"]
            .as_object()
            .unwrap()
            .values()
            .any(|u| u["name"] == "Viewer" && u["cap"] == 13)
    );
    assert!(!store.to_string().contains(&api_key));
    // Import persists the scanned index so the next start is warm.
    let cache = path.join("state.library");
    let mode = fs::metadata(&cache).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let index = fs::read_to_string(cache).unwrap();
    assert!(index.contains("Film.mkv") && !index.contains(&api_key));
}
#[test]
fn metadata_import_repeats_without_touching_users_or_watch_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    let config = path.join("config");
    let state = path.join("state");
    let db = path.join("jellyfin.db");
    let movies = path.join("Movies");
    fs::create_dir_all(&movies).unwrap();
    fs::copy("tests/fixtures/dual.mkv", movies.join("Film.mkv")).unwrap();
    fs::write(
        &config,
        json!({"state":state,"api_key":uuid::Uuid::new_v4().to_string(),"movies":[movies]})
            .to_string(),
    )
    .unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE Users(Id,Username,MaxParentalRatingScore);
 CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite);
 CREATE TABLE BaseItems(Id,Path,Type,Name,OfficialRating,Overview,ProductionYear,Genres,IndexNumber,ParentIndexNumber);
 INSERT INTO Users VALUES(1,'Viewer',10);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO BaseItems VALUES(2,?1,'MediaBrowser.Controller.Entities.Movies.Movie','Film','PG','',2000,'',NULL,NULL);
         ",
        [movies.join("Film.mkv").to_str().unwrap()],
    )
    .unwrap();
    c.execute("INSERT INTO UserData VALUES(1,2,'',1,0,1)", [])
        .unwrap();
    drop(c);
    let run = |cmd: &str| {
        Command::new(env!("CARGO_BIN_EXE_corrosion"))
            .arg(&config)
            .arg(cmd)
            .arg(&db)
            .output()
            .unwrap()
    };
    let first = run("import");
    assert!(first.status.success());
    let report: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        (&report["users"], &report["matched"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(report["meta_items"], 1);
    let users = fs::read(&state).unwrap();
    // Users import once; metadata refreshes any number of times.
    assert!(!run("import").status.success());
    for _ in 0..2 {
        let again = run("import-metadata");
        assert!(again.status.success());
        let report: Value = serde_json::from_slice(&again.stdout).unwrap();
        assert_eq!(
            (&report["users"], &report["meta_items"]),
            (&json!(0), &json!(1))
        );
        assert_eq!(fs::read(&state).unwrap(), users);
    }
    let meta = path.join("state.meta");
    assert_eq!(
        fs::metadata(&meta).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
// A database snapshot copied away from Jellyfin's data folder needs the metadata
// folder named. Traversal, outside paths and missing files count as missing.
#[test]
fn snapshot_import_uses_the_named_metadata_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    let config = path.join("config");
    let state = path.join("state");
    let movies = path.join("Movies");
    fs::create_dir_all(&movies).unwrap();
    fs::copy("tests/fixtures/dual.mkv", movies.join("Film.mkv")).unwrap();
    let metadata = path.join("jellyfin/metadata");
    fs::create_dir_all(metadata.join("library/aa")).unwrap();
    fs::copy("web/favicon-32.png", metadata.join("library/aa/poster.png")).unwrap();
    fs::copy("web/favicon-32.png", path.join("jellyfin/secret.png")).unwrap();
    fs::copy("web/favicon-32.png", path.join("outside.png")).unwrap();
    // A flat snapshot folder: its parent has no metadata folder.
    let snapshot = path.join("snapshot");
    fs::create_dir_all(&snapshot).unwrap();
    let db = snapshot.join("jellyfin.db");
    fs::write(
        &config,
        json!({"state":state,"api_key":uuid::Uuid::new_v4().to_string(),"movies":[movies]})
            .to_string(),
    )
    .unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE BaseItems(Id,Path,Type,Name,OfficialRating,Overview,ProductionYear,Genres,IndexNumber,ParentIndexNumber);
         CREATE TABLE BaseItemImageInfos(Id,Path,ImageType,ItemId);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO BaseItems VALUES(2,?1,'MediaBrowser.Controller.Entities.Movies.Movie','Film','PG','',2000,'',NULL,NULL)",
        [movies.join("Film.mkv").to_str().unwrap()],
    )
    .unwrap();
    for (id, file, kind) in [
        (1, "%MetadataPath%/library/aa/missing.png".to_owned(), 2),
        (2, "%MetadataPath%/../secret.png".to_owned(), 4),
        (3, path.join("outside.png").display().to_string(), 5),
        (4, "%MetadataPath%/library/aa/poster.png".to_owned(), 0),
    ] {
        c.execute(
            "INSERT INTO BaseItemImageInfos VALUES(?1,?2,?3,2)",
            rusqlite::params![id, file, kind],
        )
        .unwrap();
    }
    drop(c);
    let run = |extra: &[&Path]| {
        let out = Command::new(env!("CARGO_BIN_EXE_corrosion"))
            .arg(&config)
            .arg("import-metadata")
            .arg(&db)
            .args(extra)
            .output()
            .unwrap();
        assert!(out.status.success());
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    // Without the folder, every %MetadataPath% file resolves under the snapshot's parent.
    let derived = run(&[]);
    assert_eq!(
        (&derived["artwork_copied"], &derived["artwork_missing"]),
        (&json!(0), &json!(4))
    );
    let named = run(&[&metadata]);
    assert_eq!(named["meta_items"], 1);
    assert_eq!(
        (&named["artwork_copied"], &named["artwork_missing"]),
        (&json!(1), &json!(3))
    );
    let meta: Value = serde_json::from_slice(&fs::read(path.join("state.meta")).unwrap()).unwrap();
    let film = &meta[movies.join("Film.mkv").to_str().unwrap()];
    assert_eq!(film["images"].as_object().unwrap().len(), 1);
    let name = film["images"]["Primary"].as_str().unwrap();
    assert_eq!(
        fs::read(path.join("artwork").join(name)).unwrap(),
        fs::read("web/favicon-32.png").unwrap()
    );
    // A database that matches nothing keeps the earlier import.
    let saved = fs::read(path.join("state.meta")).unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute("DELETE FROM BaseItems", []).unwrap();
    drop(c);
    assert_eq!(run(&[&metadata])["meta_items"], 0);
    assert_eq!(fs::read(path.join("state.meta")).unwrap(), saved);
}
// A WAL-mode snapshot in a folder the importer cannot write still imports,
// even when the path needs URI escapes. A snapshot with uncheckpointed WAL
// rows is refused, never imported without them.
#[test]
fn wal_snapshot_in_a_read_only_folder_imports_users_and_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    let config = path.join("config");
    let state = path.join("state");
    let movies = path.join("Movies");
    let live = path.join("live");
    let clean = path.join("clean ?#%25 dir");
    let dirty = path.join("dirty");
    for d in [&movies, &live, &clean, &dirty] {
        fs::create_dir_all(d).unwrap();
    }
    fs::copy("tests/fixtures/dual.mkv", movies.join("Film.mkv")).unwrap();
    fs::write(
        &config,
        json!({"state":state,"api_key":uuid::Uuid::new_v4().to_string(),"movies":[movies]})
            .to_string(),
    )
    .unwrap();
    let source = live.join("jellyfin.db");
    let c = rusqlite::Connection::open(&source).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    c.execute_batch(
        "CREATE TABLE Users(Id,Username,MaxParentalRatingScore);
 CREATE TABLE UserData(UserId,ItemId,CustomDataKey,Played,PlaybackPositionTicks,IsFavorite);
 CREATE TABLE BaseItems(Id,Path,Type,Name,OfficialRating,Overview,ProductionYear,Genres,IndexNumber,ParentIndexNumber);
 INSERT INTO Users VALUES(1,'Viewer',10);
 INSERT INTO UserData VALUES(1,2,'',1,0,1);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO BaseItems VALUES(2,?1,'MediaBrowser.Controller.Entities.Movies.Movie','Film','PG','',2000,'',NULL,NULL)",
        [movies.join("Film.mkv").to_str().unwrap()],
    )
    .unwrap();
    c.pragma_update(None, "wal_checkpoint", "TRUNCATE").unwrap();
    fs::copy(&source, clean.join("jellyfin.db")).unwrap();
    // A hot copy taken while a later row is only in the WAL.
    c.execute("INSERT INTO Users VALUES(2,'Late',NULL)", [])
        .unwrap();
    for f in ["jellyfin.db", "jellyfin.db-wal"] {
        fs::copy(live.join(f), dirty.join(f)).unwrap();
    }
    assert!(fs::metadata(dirty.join("jellyfin.db-wal")).unwrap().len() > 0);
    drop(c);
    let run = |cmd: &str, db: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_corrosion"))
            .arg(&config)
            .arg(cmd)
            .arg(db)
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| serde_json::from_slice::<Value>(&out.stdout).unwrap())
    };
    for d in [&clean, &dirty] {
        fs::set_permissions(d, fs::Permissions::from_mode(0o555)).unwrap();
    }
    let refused = (
        run("import", &dirty.join("jellyfin.db")),
        run("import-metadata", &dirty.join("jellyfin.db")),
    );
    let wrote = state.exists();
    let (first, again) = (
        run("import", &clean.join("jellyfin.db")),
        run("import-metadata", &clean.join("jellyfin.db")),
    );
    // Nothing was written next to either snapshot.
    let files = [&clean, &dirty].map(|d| fs::read_dir(d).unwrap().count());
    for d in [&clean, &dirty] {
        fs::set_permissions(d, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(refused, (None, None));
    assert!(!wrote);
    let first = first.unwrap();
    assert_eq!(
        (&first["users"], &first["matched"], &first["meta_items"]),
        (&json!(1), &json!(1), &json!(1))
    );
    assert_eq!(again.unwrap()["meta_items"], 1);
    assert_eq!(files, [1, 2]);
}
