use super::*;
use std::{
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};

fn fixture(to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy("tests/fixtures/dual.mkv", to).unwrap();
}
fn png(to: &Path, w: u32) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    image::RgbImage::new(w, 8).save(to).unwrap();
}
async fn names(get: &impl Fn(&str) -> RequestBuilder, path: &str) -> Vec<String> {
    value(get(path)).await["Items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap().to_owned())
        .collect()
}

// NFO files without ratings and no sidecar art: Jellyfin's database supplies
// ratings, titles and artwork. Imported ratings gate capped users exactly as NFO ratings.
#[tokio::test]
async fn jellyfin_metadata_and_artwork_fill_missing_nfo_fields() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let movies = root.join("Movies");
    let shows = root.join("Shows");
    // A movie in a release subfolder; its NFO sits in the movie folder and has no rating.
    let ten = movies.join("Ten Things (1999)");
    fixture(&ten.join("Release.1080p/Ten.Things.1999.1080p.BluRay.x264.mkv"));
    fs::write(
        ten.join("movie.nfo"),
        "<movie><title>10 Things I Hate About You</title></movie>",
    )
    .unwrap();
    let bare = movies.join("Bare.Movie.2020.1080p.WEBDL.mkv");
    fixture(&bare);
    let unknown = movies.join("Unknown.mkv");
    fixture(&unknown);
    // Hidden temporaries never become items.
    for hidden in [".remux_Bare.mkv", "._Bare.mkv", ".Trash-1000/Old.mkv"] {
        fixture(&movies.join(hidden));
    }
    let series = shows.join("Series");
    fixture(&series.join("Season 1/Series.S01E02.Second.720p.mkv"));
    fixture(&series.join("Season 1/Series.S01E01.mkv"));
    fixture(&series.join("Season 1/Series.S01E03.Unrated.mkv"));
    fs::write(
        series.join("Season 1/Series.S01E03.Unrated.nfo"),
        "<episodedetails><title>Unrated Ep</title><mpaa>NR</mpaa></episodedetails>",
    )
    .unwrap();

    // Jellyfin data and metadata directories.
    let data = root.join("jf/data");
    let library = root.join("jf/metadata/library/aa");
    png(&library.join("poster.png"), 12);
    png(&library.join("backdrop.png"), 32);
    png(&library.join("logo.png"), 16);
    png(&root.join("outside/secret.png"), 20);
    symlink(root.join("outside/secret.png"), library.join("thumb.png")).unwrap();
    fs::write(library.join("fake.jpg"), b"not an image").unwrap();
    fs::create_dir_all(&data).unwrap();
    let db = data.join("jellyfin.db");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE BaseItems(Id,Path,Type,Name,OfficialRating,Overview,ProductionYear,Genres,IndexNumber,ParentIndexNumber);
         CREATE TABLE BaseItemImageInfos(Id,Path,ImageType,ItemId);",
    )
    .unwrap();
    let movie = "MediaBrowser.Controller.Entities.Movies.Movie";
    let tv = "MediaBrowser.Controller.Entities.TV.";
    // Id, Path, Type, Name, OfficialRating, ProductionYear, Genres, IndexNumber.
    type Row<'a> = (
        i64,
        String,
        String,
        &'a str,
        &'a str,
        Option<i64>,
        &'a str,
        Option<i64>,
    );
    let rows: [Row; 6] = [
        // Stored by movie folder, with a trailing slash.
        (
            1,
            format!("{}/", ten.display()),
            movie.into(),
            "Ten (db)",
            "PG-13",
            Some(1999),
            "Comedy|Romance",
            None,
        ),
        // Stored by file path.
        (
            2,
            bare.display().to_string(),
            movie.into(),
            "Bare Movie",
            "R",
            Some(2020),
            "Drama",
            None,
        ),
        (
            3,
            series.display().to_string(),
            format!("{tv}Series"),
            "The Series",
            "TV-PG",
            Some(2001),
            "Drama",
            None,
        ),
        (
            4,
            series
                .join("Season 1/Series.S01E01.mkv")
                .display()
                .to_string(),
            format!("{tv}Episode"),
            "Pilot",
            "",
            None,
            "",
            Some(1),
        ),
        // Outside every configured root: never imported.
        (
            5,
            "/elsewhere/Other.mkv".into(),
            movie.into(),
            "Other",
            "G",
            None,
            "",
            None,
        ),
        // A person has no media path to match.
        (
            6,
            library.display().to_string(),
            "MediaBrowser.Controller.Entities.Person".into(),
            "Actor",
            "",
            None,
            "",
            None,
        ),
    ];
    for (id, path, ty, name, rating, year, genres, index) in rows {
        c.execute(
            "INSERT INTO BaseItems VALUES(?1,?2,?3,?4,?5,'Overview',?6,?7,?8,1)",
            rusqlite::params![id, path, ty, name, rating, year, genres, index],
        )
        .unwrap();
    }
    for (id, path, kind, item) in [
        (1, "%MetadataPath%/library/aa/poster.png".to_string(), 0, 1),
        // The second Primary for the same item is ignored.
        (2, library.join("logo.png").display().to_string(), 0, 1),
        (3, library.join("backdrop.png").display().to_string(), 2, 3),
        (4, library.join("logo.png").display().to_string(), 4, 3),
        (5, library.join("thumb.png").display().to_string(), 5, 3),
        (6, library.join("fake.jpg").display().to_string(), 0, 2),
        (7, library.join("missing.png").display().to_string(), 0, 2),
        (8, library.join("poster.png").display().to_string(), 0, 4),
    ] {
        c.execute(
            "INSERT INTO BaseItemImageInfos VALUES(?1,?2,?3,?4)",
            rusqlite::params![id, path, kind, item],
        )
        .unwrap();
    }
    drop(c);

    let cfg = json!({"movies":[movies],"shows":[shows],"state":root.join("state"),"api_key":id()});
    let app = Server::new(serde_json::from_value(cfg).unwrap());
    // State the import must never touch.
    auth::change(&app, |db| {
        db.users.get_mut(ADMIN).unwrap().watch.insert(
            "x".into(),
            auth::WatchState {
                played: true,
                ..Default::default()
            },
        );
        Ok(())
    })
    .unwrap();
    let state = fs::read(&app.cfg.state).unwrap();
    let report = import::metadata(&app, db.to_str().unwrap(), None).unwrap();
    assert_eq!((report.meta_items, report.artwork_copied), (4, 3));
    // The symlinked thumb and the missing file; the invalid image opened fine.
    assert_eq!(report.artwork_missing, 2);
    assert_eq!(report.users, 0);
    // Repeatable: the same files, no duplicates, state unchanged.
    assert_eq!(
        import::metadata(&app, db.to_str().unwrap(), None).unwrap(),
        report
    );
    assert_eq!(fs::read(&app.cfg.state).unwrap(), state);
    let art = root.join("artwork");
    assert_eq!(
        fs::metadata(&art).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let copied = fs::read_dir(&art).unwrap().flatten().collect::<Vec<_>>();
    assert_eq!(copied.len(), 3);
    for f in &copied {
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    let meta = library::meta_path(&app.cfg.state);
    assert_eq!(
        fs::metadata(&meta).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!fs::read_to_string(&meta).unwrap().contains("Actor"));

    app.scan_now();
    let base = serve(app.clone().router()).await;
    let http = Client::new();
    let key = app.cfg.api_key.clone();
    let get = |path: &str| {
        http.get(format!("{base}{path}"))
            .header("x-emby-token", &key)
    };
    let mut all = names(&get, "/Items?IncludeItemTypes=Movie").await;
    all.sort();
    assert_eq!(all, ["10 Things I Hate About You", "Bare Movie", "Unknown"]);
    let find = async |term: &str| {
        value(get(&format!("/Items?SearchTerm={term}"))).await["Items"][0].clone()
    };
    let ten = find("10 Things").await;
    // The NFO title wins; the database fills the rating, genres and art.
    assert_eq!(ten["OfficialRating"], "PG-13");
    assert_eq!(ten["Genres"], json!(["Comedy", "Romance"]));
    assert_eq!(ten["ProductionYear"], 1999);
    assert_eq!(ten["Overview"], "Overview");
    let poster = expect(
        get(&format!(
            "/Items/{}/Images/Primary",
            ten["Id"].as_str().unwrap()
        )),
        200,
    )
    .await;
    assert_eq!(poster.headers()["content-type"], "image/png");
    assert_eq!(
        poster.bytes().await.unwrap(),
        fs::read(library.join("poster.png")).unwrap()
    );
    assert_eq!(ten["PrimaryImageAspectRatio"], 1.5);
    // A database without the Blurhash column imports images and no hashes.
    assert!(ten["ImageBlurHashes"].is_null());
    let bare = find("Bare").await;
    assert_eq!(bare["OfficialRating"], "R");
    // Invalid and missing image files are skipped.
    assert!(bare["ImageTags"]["Primary"].is_null());

    let show = find("The Series").await;
    let sid = show["Id"].as_str().unwrap();
    assert_eq!(show["OfficialRating"], "TV-PG");
    assert!(!show["ImageTags"]["Logo"].is_null());
    // A symlinked source image is never copied.
    assert!(show["ImageTags"]["Thumb"].is_null());
    let episodes = value(get(&format!("/Shows/{sid}/Episodes"))).await;
    let episodes = episodes["Items"].as_array().unwrap();
    let pilot = episodes.iter().find(|e| e["Name"] == "Pilot").unwrap();
    assert_eq!(pilot["IndexNumber"], 1);
    assert!(!pilot["ImageTags"]["Primary"].is_null());
    // No NFO and no database row: numbers and title from the file name.
    let second = episodes.iter().find(|e| e["IndexNumber"] == 2).unwrap();
    assert_eq!(second["Name"], "Series S01E02 Second");
    assert_eq!(second["ParentIndexNumber"], 1);
    // Episodes fall back to the series backdrop.
    assert_eq!(second["ParentBackdropItemId"], sid);
    assert_eq!(second["ParentBackdropImageTags"], show["BackdropImageTags"]);
    expect(
        get(&format!("/Items/{sid}/Images/Backdrop?Width=8&Format=jpg")),
        200,
    )
    .await;

    // A capped user sees imported ratings within the cap, plus episodes that
    // inherit their series rating; explicitly unrated episodes stay hidden.
    app.db.lock().unwrap().users.get_mut(ADMIN).unwrap().cap = Some(13);
    assert_eq!(
        names(&get, "/Items?IncludeItemTypes=Movie").await,
        ["10 Things I Hate About You"]
    );
    assert_eq!(
        names(&get, "/Items?IncludeItemTypes=Series").await,
        ["The Series"]
    );
    let mut visible_eps = names(&get, "/Items?IncludeItemTypes=Episode").await;
    visible_eps.sort();
    assert_eq!(visible_eps, ["Pilot", "Series S01E02 Second"]);

    // The artwork directory is never followed through a symlink.
    let moved = root.join("moved");
    fs::rename(&art, &moved).unwrap();
    symlink(&moved, &art).unwrap();
    app.db.lock().unwrap().users.get_mut(ADMIN).unwrap().cap = None;
    expect(
        get(&format!(
            "/Items/{}/Images/Primary",
            ten["Id"].as_str().unwrap()
        )),
        404,
    )
    .await;
}

// BaseItemImageInfos.Blurhash becomes ImageBlurHashes[kind][tag] for each
// imported image. Episodes carry the hash of the series backdrop they link.
#[tokio::test]
async fn jellyfin_blurhashes_are_emitted_per_image_tag() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let movies = root.join("Movies");
    let shows = root.join("Shows");
    let film = movies.join("Film/Film.mkv");
    fixture(&film);
    // A local sidecar poster overrides the imported one and its BlurHash.
    let sidecar = movies.join("Other/Other.mkv");
    fixture(&sidecar);
    png(&movies.join("Other/poster.png"), 10);
    let series = shows.join("Show");
    let episode = series.join("Season 1/Show.S01E01.mkv");
    fixture(&episode);
    let library = root.join("jf/metadata/library");
    png(&library.join("aa/poster.png"), 12);
    png(&library.join("aa/backdrop.png"), 32);
    png(&library.join("bb/backdrop.png"), 24);
    let data = root.join("jf/data");
    fs::create_dir_all(&data).unwrap();
    let db = data.join("jellyfin.db");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE BaseItems(Id,Path,Type,Name,OfficialRating,Overview,ProductionYear,Genres,IndexNumber,ParentIndexNumber);
         CREATE TABLE BaseItemImageInfos(Id,Path,ImageType,ItemId,Blurhash);",
    )
    .unwrap();
    let ty = "MediaBrowser.Controller.Entities.";
    for (id, path, kind) in [
        (1, &film, "Movies.Movie"),
        (2, &series, "TV.Series"),
        (3, &episode, "TV.Episode"),
        (4, &sidecar, "Movies.Movie"),
    ] {
        c.execute(
            "INSERT INTO BaseItems VALUES(?1,?2,?3,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
            rusqlite::params![id, path.display().to_string(), format!("{ty}{kind}")],
        )
        .unwrap();
    }
    let (poster, backdrop, show) = (
        "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
        "L6PZfSi_.AyE_3t7t7R**0o#DgR4",
        "LKO2?U%2Tw=w]~RBVZRi};RPxuwH",
    );
    for (id, file, kind, item, hash) in [
        (1, "aa/poster.png", 0, 1, Some(poster)),
        (2, "aa/backdrop.png", 2, 1, Some(backdrop)),
        (3, "bb/backdrop.png", 2, 2, Some(show)),
        // Not BlurHash text, and no hash at all: never emitted.
        (4, "aa/poster.png", 0, 3, Some("<b>\"x\"</b>")),
        (5, "bb/backdrop.png", 0, 2, None),
        (6, "aa/poster.png", 0, 4, Some(poster)),
        (7, "aa/backdrop.png", 2, 4, Some(backdrop)),
    ] {
        c.execute(
            "INSERT INTO BaseItemImageInfos VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![
                id,
                library.join(file).display().to_string(),
                kind,
                item,
                hash
            ],
        )
        .unwrap();
    }
    // Jellyfin 10.11 stores BlurHash text as a UTF-8 BLOB.
    c.execute(
        "UPDATE BaseItemImageInfos SET Blurhash = CAST(Blurhash AS BLOB) WHERE Id IN (1, 3, 7)",
        [],
    )
    .unwrap();
    let blobs: i64 = c
        .query_row(
            "SELECT count(*) FROM BaseItemImageInfos WHERE typeof(Blurhash) = 'blob'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(blobs, 3);
    drop(c);
    let cfg = json!({"movies":[movies],"shows":[shows],"state":root.join("state"),"api_key":id()});
    let app = Server::new(serde_json::from_value(cfg).unwrap());
    let report = import::metadata(&app, db.to_str().unwrap(), None).unwrap();
    assert_eq!((report.meta_items, report.artwork_copied), (4, 3));
    app.scan_now();
    let items = app.items.read().unwrap().clone();
    let get = |path: &Path| {
        items
            .iter()
            .find(|i| i.path == path)
            .unwrap()
            .data()
            .clone()
    };
    let (movie, show_item, ep) = (get(&film), get(&series), get(&episode));
    let tag = |x: &V, label: &str| x["ImageTags"][label].as_str().unwrap().to_owned();
    assert_eq!(
        movie["ImageBlurHashes"],
        json!({"Primary": {tag(&movie, "Primary"): poster}, "Backdrop": {tag(&movie, "Backdrop"): backdrop}})
    );
    assert_eq!(
        show_item["ImageBlurHashes"],
        json!({"Backdrop": {tag(&show_item, "Backdrop"): show}})
    );
    assert!(!tag(&ep, "Primary").is_empty());
    assert_eq!(
        ep["ParentBackdropImageTags"],
        json!([tag(&show_item, "Backdrop")])
    );
    assert_eq!(
        ep["ImageBlurHashes"],
        json!({"Backdrop": {tag(&show_item, "Backdrop"): show}})
    );
    let other = get(&sidecar);
    assert_eq!(
        other["ImageBlurHashes"],
        json!({"Backdrop": {tag(&other, "Backdrop"): backdrop}})
    );
    assert_ne!(tag(&other, "Primary"), tag(&movie, "Primary"));
    // The persisted index keeps them.
    let (cached, _, _) = library::load(&app.cfg, &app.tag_key);
    let cached = cached.iter().find(|i| i.path == film).unwrap();
    assert_eq!(cached.data()["ImageBlurHashes"], movie["ImageBlurHashes"]);
}
