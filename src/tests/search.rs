use super::*;
use std::path::Path;

fn add(path: &Path, nfo: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::copy("tests/fixtures/blue.webm", path).unwrap();
    fs::write(path.with_extension("nfo"), nfo).unwrap();
}
fn movie(root: &Path, file: &str, title: &str, rating: &str, year: u32, genres: &[&str]) {
    let genres = genres
        .iter()
        .map(|g| format!("<genre>{g}</genre>"))
        .collect::<String>();
    add(
        &root.join(format!("Movies/{file}.webm")),
        &format!(
            "<movie><title>{title}</title><mpaa>{rating}</mpaa><year>{year}</year>{genres}<plot>A tale of hope.</plot></movie>"
        ),
    );
}
// The base site adds The Film (PG), Restricted (R) and the episode Pilot (G).
async fn library() -> Site {
    let s = Site::new(json!({})).await;
    let root = s._dir.path();
    for (file, title, rating, year, genres) in [
        (
            "interstellar",
            "Interstellar",
            "PG-13",
            2014,
            &["Science Fiction"][..],
        ),
        (
            "shawshank",
            "The Shawshank Redemption",
            "R",
            1994,
            &["Drama"],
        ),
        ("spiderman", "Spider-Man", "PG-13", 2002, &["Action"]),
        (
            "amazing",
            "The Amazing Spider-Man",
            "PG-13",
            2012,
            &["Action"],
        ),
        ("walle", "WALL·E", "G", 2008, &["Animation", "Comedy"]),
        ("amelie", "Amélie", "R", 2001, &["Comedy", "Romance"]),
        ("garden", "Garden State", "R", 2004, &["Comedy", "Drama"]),
        ("mean", "Mean Girls", "PG-13", 2004, &["Comedy", "Drama"]),
        ("pilot", "Pilot", "G", 1990, &["Drama"]),
        ("300", "300", "R", 2006, &["Action"]),
        ("dash", "-Dash-", "G", 2006, &["Action"]),
    ] {
        movie(root, file, title, rating, year, genres);
    }
    let rock = root.join("Shows/30 Rock");
    fs::create_dir_all(&rock).unwrap();
    fs::write(
        rock.join("tvshow.nfo"),
        "<tvshow><title>30 Rock</title><mpaa>TV-14</mpaa><genre>Comedy</genre></tvshow>",
    )
    .unwrap();
    add(
        &rock.join("Season 1/30.Rock.S01E01.webm"),
        "<episodedetails><title>Pilot</title><mpaa>TV-14</mpaa><season>1</season><episode>1</episode></episodedetails>",
    );
    s.app.scan_now();
    s
}
async fn names(s: &Site, token: Option<&str>, path: &str) -> Vec<String> {
    let req = match token {
        Some(t) => s.public("GET", path).bearer_auth(t),
        None => s.req("GET", path),
    };
    let v = value(req).await;
    let list = v.get("SearchHints").unwrap_or(&v["Items"]);
    list.as_array()
        .unwrap()
        .iter()
        .map(|i| i["Name"].as_str().unwrap().to_owned())
        .collect()
}
async fn kid(s: &Site, cap: u32) -> String {
    let user = s
        .post(
            "/account/users",
            json!({"Username":"kid","MaxParentalRatingScore":cap}),
        )
        .await;
    let pw = s
        .post("/account/passwords", json!({"UserId":user["Id"]}))
        .await;
    value(
        s.public("POST", "/Users/AuthenticateByName")
            .json(&json!({"Username":"kid","Pw":pw["Password"]})),
    )
    .await["AccessToken"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn typo_tolerant_ranked_search() {
    let s = library().await;
    let first = async |term: &str| {
        let hints = names(&s, None, &format!("/Search/Hints?SearchTerm={term}")).await;
        let items = names(&s, None, &format!("/Users/admin/Items?searchTerm={term}")).await;
        assert_eq!(hints, items, "{term}");
        hints.first().cloned().unwrap_or_default()
    };
    for (term, title) in [
        ("interstelar", "Interstellar"),
        ("INTERSTELLAR", "Interstellar"),
        ("shawshnk", "The Shawshank Redemption"),
        ("spiderman", "Spider-Man"),
        ("spider%20man", "Spider-Man"),
        ("walle", "WALL·E"),
        ("wall-e", "WALL·E"),
        ("amelie", "Amélie"),
        ("30rock", "30 Rock"),
        ("30%20rock", "30 Rock"),
        ("garden%20stat", "Garden State"),
    ] {
        assert_eq!(first(term).await, title, "{term}");
    }
    // Every token must match: genre and year.
    let mut both = names(&s, None, "/Search/Hints?SearchTerm=comedy%202004").await;
    both.sort();
    assert_eq!(both, ["Garden State", "Mean Girls"]);
    // Title words, then series name, so the episode follows its series.
    assert_eq!(
        names(&s, None, "/Search/Hints?SearchTerm=30%20rock").await,
        ["30 Rock", "Pilot"]
    );
    let pilot = value(s.req("GET", "/Search/Hints?SearchTerm=30%20rock%20pilot")).await;
    assert_eq!(pilot["TotalRecordCount"], 1);
    assert_eq!(pilot["SearchHints"][0]["Type"], "Episode");
    // Equal title scores: the movie ranks above both episodes named Pilot.
    let pilot = value(s.req("GET", "/Search/Hints?SearchTerm=pilot")).await;
    let kinds = pilot["SearchHints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["Type"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["Movie", "Episode", "Episode"]);
    assert_eq!(
        pilot["SearchHints"][0]["ItemId"],
        pilot["SearchHints"][0]["Id"]
    );
    // The exact title outranks a later word match.
    assert_eq!(
        names(&s, None, "/Search/Hints?SearchTerm=spider").await,
        ["Spider-Man", "The Amazing Spider-Man"]
    );
    // Views never match a term, and overview words rank last.
    assert!(
        names(&s, None, "/Search/Hints?SearchTerm=movies")
            .await
            .is_empty()
    );
    assert_eq!(
        names(&s, None, "/Items?searchTerm=hope&IncludeItemTypes=Movie")
            .await
            .len(),
        11
    );
    // An explicit sort still wins over relevance.
    assert_eq!(
        names(
            &s,
            None,
            "/Items?searchTerm=spider&SortBy=SortName&SortOrder=Descending"
        )
        .await,
        ["The Amazing Spider-Man", "Spider-Man"]
    );
}

#[tokio::test]
async fn search_never_returns_titles_above_the_parental_cap() {
    let s = library().await;
    let token = kid(&s, 10).await;
    for term in [
        "interstelar",
        "interstellar",
        "shawshank",
        "amelie",
        "restricted",
        "30%20rock",
        "comedy%202004",
        "spider",
    ] {
        for path in ["/Search/Hints", "/Items", "/Users/admin/Items"] {
            let path = format!("{path}?SearchTerm={term}");
            if path.starts_with("/Users") {
                expect(s.public("GET", &path).bearer_auth(&token), 403).await;
                continue;
            }
            assert!(names(&s, Some(&token), &path).await.is_empty(), "{path}");
        }
    }
    // Titles within the cap still match; the TV-14 Pilot of 30 Rock does not.
    assert_eq!(
        names(&s, Some(&token), "/Search/Hints?SearchTerm=pilot").await,
        ["Pilot", "Pilot"]
    );
    assert_eq!(
        names(&s, Some(&token), "/Search/Hints?SearchTerm=wal").await,
        ["WALL·E"]
    );
}

#[tokio::test]
async fn name_starts_with_and_name_less_than_jump() {
    let s = library().await;
    let movies = "/Items?IncludeItemTypes=Movie&SortBy=SortName";
    assert_eq!(
        names(&s, None, &format!("{movies}&NameStartsWith=s")).await,
        ["Spider-Man"]
    );
    assert_eq!(
        names(&s, None, &format!("{movies}&NameStartsWith=T")).await,
        [
            "The Amazing Spider-Man",
            "The Film",
            "The Shawshank Redemption"
        ]
    );
    // Accents fold, so A includes Amélie.
    assert_eq!(
        names(&s, None, &format!("{movies}&NameStartsWith=A")).await,
        ["Amélie"]
    );
    // The # bucket: names before A. Leading punctuation is ignored.
    assert_eq!(
        names(&s, None, &format!("{movies}&NameLessThan=A")).await,
        ["300"]
    );
    assert_eq!(
        names(&s, None, &format!("{movies}&NameStartsWith=d")).await,
        ["-Dash-"]
    );
    let shows = "/Users/admin/Items?IncludeItemTypes=Series&Recursive=true";
    assert_eq!(
        names(&s, None, &format!("{shows}&NameLessThan=A")).await,
        ["30 Rock"]
    );
}

#[tokio::test]
async fn similar_ranks_by_shared_genres_within_kind_and_cap() {
    let s = library().await;
    let id = async |term: &str| {
        value(s.req(
            "GET",
            &format!("/Items?SearchTerm={term}&IncludeItemTypes=Movie"),
        ))
        .await["Items"][0]["Id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let garden = id("garden%20state").await;
    // Both genres first, then one shared genre in library order. Never the
    // item itself and never another kind.
    assert_eq!(
        names(&s, None, &format!("/Items/{garden}/Similar?Limit=4")).await,
        ["Mean Girls", "Restricted", "Amélie", "The Film"]
    );
    // No visible movie shares a genre with WALL·E: the rest of the movies the
    // child may see, in library order.
    let token = kid(&s, 10).await;
    let walle = id("walle").await;
    assert_eq!(
        names(&s, Some(&token), &format!("/Items/{walle}/Similar")).await,
        ["-Dash-", "The Film", "Pilot"]
    );
    expect(
        s.public("GET", &format!("/Items/{garden}/Similar"))
            .bearer_auth(&token),
        404,
    )
    .await;
}

// Repeated or excess tokens never multiply the work per item.
#[tokio::test]
async fn huge_repeated_token_queries_stay_bounded() {
    let s = library().await;
    for term in [
        "the%20".repeat(5000),
        (0..2000).map(|n| format!("w{n}%20")).collect(),
    ] {
        let start = Instant::now();
        let hints = value(s.req("GET", &format!("/Search/Hints?SearchTerm={term}"))).await;
        let items = value(s.req("GET", &format!("/Items?searchTerm={term}"))).await;
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(hints["TotalRecordCount"], items["TotalRecordCount"]);
    }
    let the = value(s.req(
        "GET",
        &format!("/Search/Hints?SearchTerm={}", "the%20".repeat(5000)),
    ))
    .await;
    assert_eq!(the["TotalRecordCount"], 3);
}
