use super::*;
pub(crate) mod genres;
use chrono::Datelike;
use std::path::Path;
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    root: PathBuf,
    pub key: String,
    data: V,
    #[serde(skip)]
    original_genres: Option<(V, V)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    genre_hint: Option<String>,
    images: Map<String, PathBuf>,
    subs: Map<usize, PathBuf>,
    rating: Rating,
    modified: Option<std::time::SystemTime>,
    // Built by Catalog::new from `data`.
    #[serde(skip)]
    search: search::Entry,
}
fn key(path: &Path) -> String {
    hash(&path.to_string_lossy())[..32].into()
}
// Path plus size and mtime. Replacing a file changes its tag, so a tagged
// URL can be cached as immutable. Without metadata, the path alone.
fn image_tag(file: &Path) -> String {
    let stamp = fs::symlink_metadata(file).ok().map(|m| {
        let mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos());
        (m.len(), mtime)
    });
    hash(&format!("{}/{stamp:?}", file.to_string_lossy()))[..32].into()
}
fn stem(p: &Path) -> &str {
    p.file_stem().and_then(|v| v.to_str()).unwrap_or("")
}
fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
// Walk from the filesystem root with O_NOFOLLOW on *every* component.
// Use the resulting descriptor for reads, never reopen the checked pathname.
pub(crate) fn open(root: &Path, p: &Path) -> Result<fs::File> {
    use rustix::fs::{Mode, OFlags, openat};
    if p == root || !root.is_absolute() || !p.starts_with(root) || !p.is_absolute() {
        return Err(MISS);
    }
    let mut dir = fs::File::open("/").map_err(|_| MISS)?;
    let mut parts = p.components().skip(1).peekable();
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err(MISS);
        };
        let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        if parts.peek().is_some() {
            flags |= OFlags::DIRECTORY;
        }
        dir = openat(&dir, name, flags, Mode::empty())
            .map_err(|_| MISS)?
            .into();
    }
    if !dir.metadata().is_ok_and(|m| m.is_file()) {
        return Err(MISS);
    }
    Ok(dir)
}
fn text(root: &Path, p: &Path) -> Result<String> {
    let mut value = String::new();
    std::io::Read::read_to_string(&mut open(root, p)?, &mut value).map_err(|_| MISS)?;
    Ok(value)
}
// Probe result for one media file. Reuse it while size and mtime match.
#[derive(Clone, Serialize, Deserialize)]
pub struct Probe {
    size: u64,
    mtime: (i64, i64),
    streams: Vec<V>,
    ticks: u64,
    #[serde(default)]
    chapters: Vec<V>,
    // PROBE_VERSION at probe time. An older entry is probed again, while the
    // saved items keep serving until the scan replaces them.
    #[serde(default)]
    version: u32,
}
// Bump when probe output changes. 1: subtitle language, flags and text kind.
// 2: chapters, and a QuickTime chapter track is no longer a subtitle stream.
// 3: Dolby Vision MP4 sample entries and range.
// 4: DTS and Opus in mp4a entries, audio titles and the commentary flag.
const PROBE_VERSION: u32 = 4;
pub type Probes = Map<PathBuf, Probe>;
// Return the probe and whether the file was opened to get it.
fn probe(root: &Path, p: &Path, meta: &fs::Metadata, cache: &Probes) -> (Probe, bool) {
    use std::os::unix::fs::MetadataExt;
    let (size, mtime) = (meta.len(), (meta.mtime(), meta.mtime_nsec()));
    let fresh = |c: &&Probe| c.size == size && c.mtime == mtime && c.version == PROBE_VERSION;
    if let Some(hit) = cache.get(p).filter(fresh) {
        return (hit.clone(), false);
    }
    // Open only containers the header reader understands.
    let read: Option<fn(&fs::File, u64) -> Option<container::Tracks>> = match ext(p).as_str() {
        "mkv" | "webm" => Some(container::mkv),
        "mp4" | "m4v" | "mov" => Some(container::mp4),
        _ => None,
    };
    let tracks = read.and_then(|read| {
        let f = open(root, p).ok()?;
        read(&f, f.metadata().ok()?.len())
    });
    let (streams, ticks, chapters) =
        tracks.map_or((vec![], 0, vec![]), |t| (t.streams, t.ticks, t.chapters));
    let probe = Probe {
        size,
        mtime,
        streams,
        ticks,
        chapters,
        version: PROBE_VERSION,
    };
    (probe, true)
}
// Parsed NFO fields. Reuse them while the NFO's size and mtime match.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Nfo {
    size: u64,
    mtime: (i64, i64),
    // First element of each name in NFO_TAGS, present even when empty.
    fields: Map<String, String>,
    genres: Vec<String>,
    // Video and audio stream details in document order.
    streams: Vec<V>,
    // NFO_VERSION at parse time. An older entry is parsed again.
    version: u32,
}
pub type Nfos = Map<PathBuf, Nfo>;
// Bump when NFO_TAGS or parsing changes.
const NFO_VERSION: u32 = 3;
const NFO_TAGS: [&str; 10] = [
    "title",
    "mpaa",
    "ratingscore",
    "plot",
    "year",
    "runtime",
    "episode",
    "season",
    "premiered",
    "aired",
];
// Sonarr writes one NFO for a multi-episode file as concatenated documents.
// Drop each XML declaration and put the documents under one root.
fn join_documents(xml: &str) -> String {
    let mut rest = xml.trim_start_matches('\u{feff}');
    let mut joined = String::from("<nfo>");
    while let Some(start) = rest.find("<?xml") {
        let Some(len) = rest[start..].find("?>") else {
            break;
        };
        joined.push_str(&rest[..start]);
        rest = &rest[start + len + 2..];
    }
    joined.push_str(rest);
    joined.push_str("</nfo>");
    joined
}
// Invalid XML yields no fields, exactly as a missing NFO.
fn parse_nfo(xml: &str, size: u64, mtime: (i64, i64)) -> Nfo {
    let mut nfo = Nfo {
        size,
        mtime,
        version: NFO_VERSION,
        ..Default::default()
    };
    let joined;
    let (doc, multiple) = match roxmltree::Document::parse(xml) {
        Ok(doc) => (doc, false),
        Err(_) => {
            joined = join_documents(xml);
            let Ok(doc) = roxmltree::Document::parse(&joined) else {
                return nfo;
            };
            (doc, true)
        }
    };
    let mut roots = vec![doc.root_element()];
    if multiple {
        // Require two or more documents and no text between them.
        let nodes = doc.root_element().children();
        let text = |n: &roxmltree::Node| n.text().is_some_and(|t| !t.trim().is_empty());
        roots = nodes.clone().filter(|n| n.is_element()).collect();
        if roots.len() < 2 || nodes.filter(|n| n.is_text()).any(|n| text(&n)) {
            return nfo;
        }
    }
    let first = roots[0];
    fn find<'a>(root: roxmltree::Node<'a, '_>, tag: &str) -> Option<&'a str> {
        let node = root.descendants().find(|n| n.has_tag_name(tag))?;
        Some(node.text().unwrap_or_default().trim())
    }
    // Fields come from the first episode, except the title and the rating.
    for tag in NFO_TAGS {
        let found = roots.iter().rev().filter_map(|r| find(*r, tag));
        let value = match tag {
            // Keep the strictest rating. An unknown label is unrated, the strictest.
            "mpaa" => found
                .max_by_key(|v| rating_score(v).unwrap_or(u32::MAX))
                .map(str::to_owned),
            "ratingscore" => found
                .max_by_key(|v| v.parse::<u32>().unwrap_or(0))
                .map(str::to_owned),
            // Join the episode titles with " / ", as Jellyfin does.
            "title" => {
                let titles: Vec<_> = found.collect();
                (!titles.is_empty()).then(|| {
                    let titles = titles.into_iter().rev().filter(|t| !t.is_empty());
                    titles.collect::<Vec<_>>().join(" / ")
                })
            }
            _ => find(first, tag).map(str::to_owned),
        };
        if let Some(text) = value {
            nfo.fields.insert(tag.into(), text);
        }
    }
    nfo.genres = first
        .descendants()
        .filter(|n| n.has_tag_name("genre"))
        .filter_map(|n| n.text())
        .map(str::to_owned)
        .collect();
    for node in first
        .descendants()
        .filter(|n| n.has_tag_name("video") || n.has_tag_name("audio"))
    {
        let ty = if node.has_tag_name("video") {
            "Video"
        } else {
            "Audio"
        };
        let value = |name: &str| {
            node.children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
                .unwrap_or("")
        };
        nfo.streams.push(json!({
            "Type": ty,
            "Codec": value("codec").to_ascii_lowercase(),
            "Width": value("width").parse::<u32>().ok(),
            "Height": value("height").parse::<u32>().ok(),
            "Channels": value("channels").parse::<u32>().ok()
        }))
    }
    nfo
}
// What every build in one scan shares: imported metadata and the NFO caches.
struct Context<'a> {
    imported: &'a Imported,
    nfos: &'a Nfos,
    fresh: Mutex<Nfos>,
    read: std::sync::atomic::AtomicUsize,
}
impl Context<'_> {
    // Stat with lstat first. A symlink is never a file here and is never read.
    // An unchanged NFO is never opened again.
    fn nfo(&self, root: &Path, p: &Path) -> Option<Nfo> {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(p).ok().filter(|m| m.is_file())?;
        let (size, mtime) = (meta.len(), (meta.mtime(), meta.mtime_nsec()));
        let fresh = |c: &&Nfo| c.size == size && c.mtime == mtime && c.version == NFO_VERSION;
        let hit = self.fresh.lock().unwrap().get(p).filter(fresh).cloned();
        let nfo = match hit.or_else(|| self.nfos.get(p).filter(fresh).cloned()) {
            Some(nfo) => nfo,
            None => {
                let xml = text(root, p).ok()?;
                self.read.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                parse_nfo(&xml, size, mtime)
            }
        };
        self.fresh.lock().unwrap().insert(p.into(), nfo.clone());
        Some(nfo)
    }
}
// Jellyfin Emby.Server.Implementations/Localization/Ratings/us.json (score, not subScore).
pub(crate) fn rating_score(value: &str) -> Option<u32> {
    let mut value = value.trim().to_ascii_uppercase();
    for prefix in ["RATED ", "US:", "USA:"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest.trim().to_owned();
            break;
        }
    }
    let score = match value.as_str() {
        "APPROVED" | "G" | "TV-G" | "TV-Y" => 0,
        "TV-Y7" | "TV-Y7-FV" => 7,
        "PG" | "TV-PG" => 10,
        "PG-13" => 13,
        "TV-14" => 14,
        "R" | "NC-17" | "TV-MA" => 17,
        "TV-X" | "TV-AO" => 18,
        _ => {
            let (base, suffix) = value.rsplit_once('-')?;
            match (base, suffix) {
                (
                    "TV-PG" | "TV-14",
                    "D" | "L" | "S" | "V" | "DL" | "DS" | "DV" | "LS" | "LV" | "SV" | "DLS" | "DLV"
                    | "DSV" | "LSV" | "DLSV",
                ) => {
                    if base == "TV-PG" {
                        10
                    } else {
                        14
                    }
                }
                ("TV-MA", "L" | "S" | "V" | "LS" | "LV" | "SV" | "LSV") => 17,
                _ => return None,
            }
        }
    };
    Some(score)
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Rating {
    Missing,
    Unrated,
    Known(u32),
}
// The smallest cap that shows an item. Only uncapped users see unrated items.
fn strictness(r: Rating) -> u32 {
    match r {
        Rating::Known(score) => score,
        _ => u32::MAX,
    }
}

impl Item {
    #[cfg(test)]
    pub fn data(&self) -> &V {
        &self.data
    }
    // The smallest cap that shows the item.
    #[cfg(test)]
    pub fn strictness(&self) -> u32 {
        strictness(self.rating)
    }
    pub fn kind(&self) -> &str {
        self.data["Type"].as_str().unwrap_or("")
    }
    fn restrict(&mut self, parent: &Item) {
        use Rating::*;
        let inherited =
            matches!(self.rating, Missing) && matches!(self.kind(), "Season" | "Episode");
        self.rating = match (self.rating, parent.rating) {
            // Seasons and episodes without their own rating tag inherit their
            // parent's rating (Kodi/Sonarr/Jellyfin rate shows in tvshow.nfo).
            // Explicit unrated or unrecognized tags (Unrated) never inherit.
            (Missing, ancestor) if matches!(self.kind(), "Season" | "Episode") => ancestor,
            // A missing ancestor supplies no extra restriction on a rated episode.
            (episode, Missing) if self.kind() == "Episode" => episode,
            (Known(child), Known(ancestor)) => Known(child.max(ancestor)),
            _ => Unrated,
        };
        if inherited
            && matches!(self.rating, Known(_))
            && self.data["OfficialRating"]
                .as_str()
                .unwrap_or("")
                .is_empty()
            && let Some(label) = parent.data["OfficialRating"]
                .as_str()
                .filter(|s| !s.is_empty())
        {
            self.data["OfficialRating"] = json!(label);
        }
    }
}
// Regular files in one directory, listed once. Symlinks never appear here.
type Files = std::collections::BTreeSet<std::ffi::OsString>;
// Metadata imported from a Jellyfin database, keyed by media path.
// NFO and sidecar files win; this fills what they lack.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Meta {
    pub kind: String,
    pub name: Option<String>,
    pub rating: Option<String>,
    pub overview: Option<String>,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub index: Option<u32>,
    pub parent_index: Option<u32>,
    // Image label to a file name in the artwork directory.
    pub images: Map<String, String>,
    // Image label to the Jellyfin BlurHash of that image.
    pub blurhashes: Map<String, String>,
}
pub fn meta_path(state: &Path) -> PathBuf {
    let mut path = state.as_os_str().to_owned();
    path.push(".meta");
    path.into()
}
// Imported artwork and resized artwork live next to the state file.
fn state_dir(state: &Path) -> &Path {
    match state.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        // A relative state file name lives in the working directory.
        _ => Path::new("."),
    }
}
pub fn art_dir(state: &Path) -> PathBuf {
    state_dir(state).join("artwork")
}
pub fn thumb_dir(state: &Path) -> PathBuf {
    state_dir(state).join("thumb-cache")
}
pub fn subtitle_dir(state: &Path) -> PathBuf {
    state_dir(state).join("subtitle-cache")
}
#[derive(Default)]
pub struct Imported {
    items: Map<String, Meta>,
    // Canonical artwork directory and the regular files in it.
    pub art: PathBuf,
    files: Files,
}
impl Imported {
    // A missing or corrupt file imports nothing.
    pub fn load(state: &Path) -> Self {
        let items = fs::read(meta_path(state))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let art = canonical(&art_dir(state)).unwrap_or_default();
        let files = fs::read_dir(&art)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name())
            .collect();
        Self { items, art, files }
    }
    // Only an entry of the same kind.
    fn get(&self, p: &Path, kind: &str) -> Option<&Meta> {
        self.items
            .get(p.to_string_lossy().trim_end_matches('/'))
            .filter(|m| m.kind == kind)
    }
    // Only a plain file name that exists in the artwork directory.
    fn image(&self, name: &str) -> Option<PathBuf> {
        let name = Path::new(name);
        let mut parts = name.components();
        match (parts.next(), parts.next()) {
            (Some(std::path::Component::Normal(n)), None) if self.files.contains(n) => {
                Some(self.art.join(n))
            }
            _ => None,
        }
    }
}
// Words that start the release tail of a file name.
const NOISE: [&str; 17] = [
    "480p", "576p", "720p", "1080p", "2160p", "4k", "bluray", "blu-ray", "bdrip", "brrip", "webdl",
    "web-dl", "webrip", "hdtv", "dvdrip", "hevc", "remux",
];
// A display title and year from a release file name: dots and underscores
// become spaces, and the release tail (resolution, source, codec, and Radarr
// quality tags such as Bluray-1080p) is cut. A closing "(2010)" is the year;
// a bare closing year counts only when a release tail followed it, so
// "Blade Runner 2049" keeps its number.
fn clean_title(stem: &str) -> (String, Option<u32>) {
    let spaced = if stem.contains(' ') {
        stem.to_owned()
    } else {
        stem.replace(['.', '_'], " ")
    };
    let words = spaced.split_whitespace().collect::<Vec<_>>();
    let noise = |w: &&str| {
        let w = w.to_ascii_lowercase();
        let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        w.split('-').any(|part| {
            NOISE.contains(&part) || matches!(part, "x264" | "x265" | "h264" | "h265" | "10bit")
        })
    };
    let end = words.iter().position(noise).unwrap_or(words.len());
    let mut kept = &words[..end];
    let year = |w: &str, bare: bool| {
        let digits = if bare {
            w
        } else {
            w.strip_prefix(['(', '['])?.strip_suffix([')', ']'])?
        };
        (digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse::<u32>().ok())
            .flatten()
            .filter(|y| YEARS.contains(&(*y as i32)))
    };
    let mut found = None;
    if let [rest @ .., last] = kept
        && !rest.is_empty()
        && let Some(y) = year(last, false)
            .or_else(|| year(last, end < words.len()).filter(|_| end < words.len()))
    {
        found = Some(y);
        kept = rest;
    }
    match kept.join(" ") {
        t if t.is_empty() => (stem.to_owned(), None),
        t => (t, found),
    }
}
// (season, episode) from S01E02, s01e02 or 1x02 in a file name.
fn episode_numbers(name: &str) -> Option<(u32, u32)> {
    let b = name.to_ascii_lowercase().into_bytes();
    let digits = |from: usize, max: usize| -> Option<(u32, usize)> {
        let n = b
            .get(from..)?
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if n == 0 || n > max {
            return None;
        }
        let v = std::str::from_utf8(&b[from..from + n]).ok()?.parse().ok()?;
        Some((v, from + n))
    };
    let edge = |i: usize| b.get(i).is_none_or(|c| !c.is_ascii_alphanumeric());
    for i in 0..b.len() {
        if i > 0 && !edge(i - 1) {
            continue;
        }
        if b[i] == b's'
            && let Some((season, j)) = digits(i + 1, 3)
            && b.get(j) == Some(&b'e')
            && let Some((episode, k)) = digits(j + 1, 4)
            && b.get(k).is_none_or(|c| !c.is_ascii_digit())
        {
            return Some((season, episode));
        }
        if let Some((season, j)) = digits(i, 2)
            && b.get(j) == Some(&b'x')
            && let Some((episode, k)) = digits(j + 1, 3)
            && edge(k)
        {
            return Some((season, episode));
        }
    }
    None
}
type Dirs = Map<PathBuf, Files>;
// Plausible production years. Others are treated as absent.
const YEARS: std::ops::RangeInclusive<i32> = 1800..=2100;
// Width over height of an image, from its header only.
fn aspect(root: &Path, art: &Path, p: &Path) -> Option<f64> {
    let file = open(image_root(root, art, p), p).ok()?;
    let (w, h) = image::ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (h > 0).then(|| w as f64 / h as f64)
}
// The root that holds an image: the library root or the artwork directory.
fn image_root<'a>(root: &'a Path, art: &'a Path, file: &Path) -> &'a Path {
    if file.starts_with(root) { root } else { art }
}
// Kodi/Sonarr season posters placed in the series folder (e.g. season01-poster.jpg).
fn season_poster(series: &Path, season: u64, dirs: &Dirs) -> Option<PathBuf> {
    let files = dirs.get(series)?;
    let bases = if season == 0 {
        vec!["season-specials-poster".into(), "season00-poster".into()]
    } else {
        vec![
            format!("season{season:02}-poster"),
            format!("season{season}-poster"),
        ]
    };
    bases
        .into_iter()
        .flat_map(|b| ["jpg", "png", "jpeg", "webp"].map(move |e| format!("{b}.{e}")))
        .find(|name| files.contains(std::ffi::OsStr::new(name)))
        .map(|name| series.join(name))
}
// `dirs` lists each walked directory. `media` is absent for folders.
fn build(
    root: &Path,
    p: &Path,
    kind: &str,
    parent: &str,
    dirs: &Dirs,
    media: Option<(&fs::Metadata, &Probe)>,
    ctx: &Context,
) -> Item {
    let imported = ctx.imported;
    let folder = media.is_none();
    let dir = if folder { p } else { p.parent().unwrap() };
    let none = Files::new();
    let files = dirs.get(dir).unwrap_or(&none);
    let listed = |p: &Path| {
        p.parent()
            .and_then(|d| dirs.get(d))
            .zip(p.file_name())
            .is_some_and(|(files, n)| files.contains(n))
    };
    let side = match kind {
        "Series" => "tvshow",
        "Season" => "season",
        _ => "movie",
    };
    let shared = dir.join(format!("{side}.nfo"));
    let own = if folder {
        shared.clone()
    } else {
        p.with_extension("nfo")
    };
    // A movie in a release subfolder shares the movie folder's NFO.
    let outer = dir
        .parent()
        .filter(|d| kind == "Movie" && dir != root && *d != root && d.starts_with(root));
    let nfo = [Some(own), Some(shared), outer.map(|d| d.join("movie.nfo"))]
        .into_iter()
        .flatten()
        .filter(|n| listed(n))
        .find_map(|n| ctx.nfo(root, &n))
        .unwrap_or_default();
    let field = |s: &str| nfo.fields.get(s).map(String::as_str);
    let tag = |s: &str| field(s).unwrap_or_default();
    let num = |s: &str| tag(s).parse::<u32>().ok();
    // Jellyfin stores a movie by its file or by its folder.
    let found = [Some(p), (!folder).then_some(dir), outer]
        .into_iter()
        .flatten()
        .find_map(|c| imported.get(c, kind));
    let rated = field("mpaa").is_some() || field("ratingscore").is_some();
    // Score an imported rating exactly as an NFO rating.
    let label = if rated {
        field("mpaa")
    } else {
        found
            .and_then(|m| m.rating.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let rating = match label.and_then(rating_score) {
        Some(score) => Rating::Known(score.max(num("ratingscore").unwrap_or(0))),
        None if rated || label.is_some() => Rating::Unrated,
        None => Rating::Missing,
    };
    let k = key(p);
    let mut images = Map::new();
    let mut tags = json!({});
    let mut blur = json!({});
    for (label, names) in [
        ("Primary", &["poster", "folder", "thumb"][..]),
        ("Backdrop", &["fanart", "backdrop"][..]),
        ("Logo", &["logo", "clearlogo"][..]),
        ("Thumb", &["thumb"][..]),
    ] {
        let mut bases = names
            .iter()
            .map(|n| format!("{}-{n}", stem(p)))
            .collect::<Vec<_>>();
        if label == "Primary" && !folder {
            bases.push(stem(p).into())
        }
        bases.extend(names.iter().map(|s| s.to_string()));
        let local = bases
            .iter()
            .flat_map(|b| ["jpg", "png", "jpeg", "webp"].map(|e| dir.join(format!("{b}.{e}"))))
            .find(|p| listed(p));
        let from_import = local.is_none();
        if let Some(file) = local.or_else(|| imported.image(found?.images.get(label)?)) {
            let tag = image_tag(&file);
            // A Jellyfin BlurHash describes only the imported image, never a local sidecar.
            if from_import && let Some(hash) = found.and_then(|m| m.blurhashes.get(label)) {
                blur[label][tag.as_str()] = json!(hash);
            }
            tags[label] = json!(tag);
            images.insert(label.into(), file);
        }
    }
    let mut genres = nfo.genres.clone();
    if genres.is_empty()
        && let Some(m) = found
    {
        genres = m.genres.clone()
    }
    let aspect = images
        .get("Primary")
        .and_then(|p| aspect(root, &imported.art, p))
        .unwrap_or(2. / 3.);
    let text_or = |nfo: &str, imported: Option<&String>| {
        Some(nfo)
            .filter(|s| !s.is_empty())
            .or(imported.map(String::as_str).filter(|s| !s.is_empty()))
            .map(str::to_owned)
    };
    let (fallback, file_year) = if folder {
        (
            p.file_name().unwrap_or_default().to_string_lossy().into(),
            None,
        )
    } else {
        clean_title(stem(p))
    };
    let name = text_or(tag("title"), found.and_then(|m| m.name.as_ref())).unwrap_or(fallback);
    // NFO <premiered> or <aired> (Kodi/Sonarr episode air date) first, else 1 January of year.
    let date = if !tag("premiered").is_empty() {
        tag("premiered")
    } else {
        tag("aired")
    };
    let premiered = chrono::NaiveDate::parse_from_str(date.get(..10).unwrap_or(""), "%Y-%m-%d")
        .ok()
        .filter(|d| YEARS.contains(&d.year()));
    let valid = |y: &u32| YEARS.contains(&(*y as i32));
    let year = num("year")
        .filter(valid)
        .or(found.and_then(|m| m.year).filter(valid))
        .or(premiered.map(|d| d.year() as u32))
        // A Radarr-style file name, "Little Fockers (2010) Bluray-1080p", is the last resort for a movie.
        .or(file_year.filter(|_| kind == "Movie"));
    let premiere = premiered
        .or(year.and_then(|y| chrono::NaiveDate::from_ymd_opt(y as i32, 1, 1)))
        .map(|d| format!("{}T00:00:00.0000000Z", d.format("%Y-%m-%d")));
    let mut data = json!({
        "PrimaryImageAspectRatio":aspect,"RunTimeTicks":0,"MediaSources":[],"MediaStreams":[],
        "GenreItems":genres.iter().map(|g|json!({"Name":g,"Id":&hash(g)[..32]})).collect::<Vec<_>>(),
        "Name": name,
        "Id": k,
        "ServerId": info()["Id"],
        "ParentId": parent,
        "Type": kind,
        "IsFolder": folder,
        "Overview": text_or(tag("plot"), found.and_then(|m| m.overview.as_ref())).unwrap_or_default(),
        "ProductionYear": year,
        "PremiereDate": premiere,
        "Genres": genres,
        "OfficialRating": label.unwrap_or_default(),
        // Fixed width, so text order is time order.
        "DateCreated": media.and_then(|m| m.0.modified().ok()).map(|t| {
            chrono::DateTime::<chrono::Utc>::from(t)
                .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
        }),
        "ImageTags": tags,
        "BackdropImageTags": tags.get("Backdrop").into_iter().collect::<Vec<_>>(),
        "LocationType": "FileSystem",
        "PlayAccess": "Full"
    });
    if blur.as_object().is_some_and(|b| !b.is_empty()) {
        data["ImageBlurHashes"] = blur;
    }
    let mut subs = Map::new();
    if let Some((meta, probe)) = media {
        let (mut streams, mut ticks) = (probe.streams.clone(), probe.ticks);
        if ticks == 0 {
            ticks = u64::from(num("runtime").unwrap_or_default()) * 600_000_000
        }
        for s in &nfo.streams {
            if !streams.iter().any(|x| x["Type"] == s["Type"]) {
                streams.push(s.clone())
            }
        }
        for file in files.iter().map(|n| dir.join(n)) {
            let e = ext(&file);
            if matches!(&*e, "vtt" | "srt")
                && (stem(&file) == stem(p) || stem(&file).starts_with(&format!("{}.", stem(p))))
            {
                let i = streams.len();
                streams.push(json!({
                    "Type": "Subtitle",
                    "IsExternal": true,
                    "IsTextSubtitleStream": true,
                    "Codec": e,
                    "Language": stem(&file).strip_prefix(stem(p)).unwrap().trim_start_matches('.'),
                    "DeliveryMethod": "External",
                    "DeliveryUrl": format!("/Videos/{k}/{k}/Subtitles/{i}/Stream.vtt")
                }));
                subs.insert(i, file);
            }
        }
        for (i, s) in streams.iter_mut().enumerate() {
            s["Index"] = json!(i);
            if let Some(c) = s["Codec"].as_str() {
                s["Codec"] = json!(container::codec(c, None))
            }
            if s["Type"] == "Subtitle" && s["IsExternal"] == false {
                s["DisplayTitle"] = json!(subtitle_title(s));
            }
            // Embedded text converts to WebVTT on request. Image subtitles cannot.
            if s["IsExternal"] == false && s["IsTextSubtitleStream"] == true {
                s["DeliveryMethod"] = json!("External");
                s["DeliveryUrl"] = json!(format!("/Videos/{k}/{k}/Subtitles/{i}/Stream.vtt"));
            }
        }
        let size = Some(meta.len());
        let bitrate = size.filter(|_| ticks > 0).map(|bytes| {
            (u128::from(bytes) * 80_000_000)
                .div_ceil(u128::from(ticks))
                .min(u128::from(u64::MAX)) as u64
        });
        let audio = main_audio(&streams).next();
        let source = json!({
            "Id": k,
            // The file name only, never a server path.
            "Name": stem(p),
            "Type": "Default",
            "Protocol": "File",
            "Container": ext(p),
            "Size":size, "Bitrate":bitrate,
            "RunTimeTicks": ticks,
            "MediaStreams": streams,
            "SupportsDirectPlay": true,
            "SupportsDirectStream": true,
            "SupportsTranscoding": false,
            "SupportsProbing": true,
            "IsInfiniteStream": false,
            "RequiresOpening": false,
            "RequiresClosing": false,
            "DefaultAudioStreamIndex": audio.map(|s| s["Index"].clone()),
            "DefaultSubtitleStreamIndex": -1,
            "DirectStreamUrl": format!("/Videos/{k}/stream?Static=true")
        });
        data["MediaType"] = json!("Video");
        data["VideoType"] = json!("VideoFile");
        data["Container"] = json!(ext(p));
        data["RunTimeTicks"] = json!(ticks);
        data["MediaStreams"] = json!(streams);
        data["MediaSources"] = json!([source]);
        // Only files with chapters carry the field, so list responses stay small.
        if !probe.chapters.is_empty() {
            data["Chapters"] = json!(probe.chapters);
        }
        // NFO first, then imported metadata, then an episode file name.
        let parsed = (kind == "Episode")
            .then(|| episode_numbers(stem(p)))
            .flatten();
        data["IndexNumber"] = json!(
            num("episode")
                .or(found.and_then(|m| m.index))
                .or(parsed.map(|n| n.1))
        );
        data["ParentIndexNumber"] = json!(
            num("season")
                .or(found.and_then(|m| m.parent_index))
                .or(parsed.map(|n| n.0))
        );
    }
    Item {
        path: p.into(),
        root: root.into(),
        key: k,
        data,
        original_genres: None,
        genre_hint: None,
        images,
        subs,
        rating,
        modified: media.and_then(|m| m.0.modified().ok()),
        search: Default::default(),
    }
}
// Audio streams that may play by default: commentary only when nothing else exists.
fn main_audio(streams: &[V]) -> impl Iterator<Item = &V> {
    let commentary = |s: &V| {
        s["IsCommentary"] == true
            || s["Title"]
                .as_str()
                .is_some_and(|t| t.to_lowercase().contains("commentary"))
    };
    let audio = || streams.iter().filter(|s| s["Type"] == "Audio");
    let all = audio().all(commentary);
    audio().filter(move |s| all || !commentary(s))
}
// Title or language, then Forced, then codec: "Commentary - Forced - SUBRIP".
fn subtitle_title(s: &V) -> String {
    let name = s["Title"]
        .as_str()
        .or(s["Language"].as_str())
        .filter(|n| !n.is_empty() && *n != "und")
        .unwrap_or("Unknown");
    let forced = (s["IsForced"] == true).then_some("Forced");
    let codec = s["Codec"].as_str().unwrap_or_default().to_uppercase();
    [Some(name), forced, Some(codec.as_str())]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" - ")
}
const MEDIA: [&str; 7] = ["mp4", "mkv", "mov", "m4v", "webm", "avi", "ts"];
// Cold probes in flight. Enough to hide NFS latency without flooding the server.
const WORKERS: usize = 8;
// List each directory once. Never follow symlinks: they are neither descended
// nor listed, so every indexed path stays under the canonical root.
// Return false if `dir` itself cannot be listed.
fn walk(dir: &Path, dirs: &mut Dirs, media: &mut Vec<(PathBuf, fs::Metadata)>) -> bool {
    let Ok(list) = fs::read_dir(dir) else {
        return false;
    };
    // Skip hidden entries: remux temporaries, AppleDouble files, trash folders.
    let mut entries = list
        .flatten()
        .filter(|e| !e.file_name().as_encoded_bytes().starts_with(b"."))
        .filter_map(|e| Some((e.file_name(), e.file_type().ok()?, e)))
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let files = entries.iter().filter(|e| e.1.is_file());
    dirs.insert(dir.into(), files.map(|e| e.0.clone()).collect());
    for (name, ty, entry) in entries {
        let p = dir.join(name);
        if ty.is_dir() {
            walk(&p, dirs, media);
        } else if ty.is_file()
            && MEDIA.contains(&ext(&p).as_str())
            && let Ok(meta) = entry.metadata()
        {
            media.push((p, meta))
        }
    }
    true
}
// Canonical form of a configured root. If the root itself is missing, as with
// an absent mount, resolve its parent so cached items can still be matched.
fn canonical(root: &Path) -> Option<PathBuf> {
    root.canonicalize()
        .ok()
        .or_else(|| Some(root.parent()?.canonicalize().ok()?.join(root.file_name()?)))
}
// Map jobs over a bounded worker pool and keep their order.
fn parallel<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let next = AtomicUsize::new(0);
    let mut out = std::iter::repeat_with(|| None)
        .take(jobs.len())
        .collect::<Vec<_>>();
    std::thread::scope(|s| {
        let workers = (0..WORKERS.min(jobs.len()))
            .map(|_| {
                s.spawn(|| {
                    let mut done = vec![];
                    loop {
                        let i = next.fetch_add(1, Relaxed);
                        let Some(job) = jobs.get(i) else { break done };
                        done.push((i, f(job)));
                    }
                })
            })
            .collect::<Vec<_>>();
        for w in workers {
            for (i, r) in w.join().unwrap() {
                out[i] = Some(r)
            }
        }
    });
    out.into_iter().flatten().collect()
}
// The scanned items with lookups built once per scan, so a request touches
// only the items it can return.
#[derive(Default)]
pub struct Catalog {
    items: Vec<Item>,
    // First position of each key.
    keys: Map<String, usize>,
    // Positions of each item kind (Movie, Series, Season, Episode, CollectionFolder).
    kinds: Map<Box<str>, Vec<usize>>,
    // Positions of the seasons and of the episodes of each series.
    seasons: Map<String, Vec<usize>>,
    episodes: Map<String, Vec<usize>>,
    // Positions of the items with each folded genre.
    genres: Map<String, Vec<usize>>,
}
impl Catalog {
    pub fn new(mut items: Vec<Item>) -> Self {
        let mut c = Self {
            keys: Map::with_capacity(items.len()),
            ..Default::default()
        };
        for (i, it) in items.iter_mut().enumerate() {
            it.search = search::Entry::new(&it.data);
            c.keys.entry(it.key.clone()).or_insert(i);
            let kind = it.kind();
            if let Some(list) = c.kinds.get_mut(kind) {
                list.push(i);
            } else {
                c.kinds.insert(kind.into(), vec![i]);
            }
            let genres = it.data["Genres"].as_array().into_iter().flatten();
            for g in genres.filter_map(V::as_str).map(search::fold) {
                let list = c.genres.entry(g).or_default();
                if list.last() != Some(&i) {
                    list.push(i)
                }
            }
            let series = it.data["SeriesId"].as_str().map(str::to_owned);
            let index = match kind {
                "Season" => &mut c.seasons,
                "Episode" => &mut c.episodes,
                _ => continue,
            };
            if let Some(series) = series {
                index.entry(series).or_default().push(i)
            }
        }
        items.shrink_to_fit();
        for v in c
            .kinds
            .values_mut()
            .chain(c.seasons.values_mut())
            .chain(c.episodes.values_mut())
            .chain(c.genres.values_mut())
        {
            v.shrink_to_fit();
        }
        c.items = items;
        c
    }
    fn at(&self, k: &str) -> Option<usize> {
        self.keys.get(k).copied()
    }
    fn of_kind(&self, kind: &str) -> &[usize] {
        self.kinds.get(kind).map_or(&[], Vec::as_slice)
    }
    fn of<'a>(&'a self, index: &'a Map<String, Vec<usize>>, k: &str) -> Vec<&'a Item> {
        index
            .get(k)
            .into_iter()
            .flatten()
            .map(|&i| &self.items[i])
            .collect()
    }
    // The item, then items of its kind that share the most genres with it,
    // then the rest of its kind. Empty for an unknown key.
    fn similar<'a>(&'a self, k: &str) -> Box<dyn Iterator<Item = &'a Item> + 'a> {
        let Some(at) = self.at(k) else {
            return Box::new(std::iter::empty());
        };
        let item = &self.items[at];
        let kind = item.kind();
        let mut shared = Map::<usize, usize>::new();
        let genres = item.data["Genres"].as_array().into_iter().flatten();
        for g in genres.filter_map(V::as_str).map(search::fold) {
            for &i in self.genres.get(&g).into_iter().flatten() {
                if self.items[i].kind() == kind {
                    *shared.entry(i).or_default() += 1
                }
            }
        }
        shared.remove(&at);
        let mut ranked = shared.into_iter().collect::<Vec<_>>();
        ranked.sort_unstable_by_key(|&(i, n)| (std::cmp::Reverse(n), i));
        let picked = ranked
            .iter()
            .map(|&(i, _)| i)
            .collect::<std::collections::HashSet<_>>();
        let rest = self
            .of_kind(kind)
            .iter()
            .copied()
            .filter(move |i| *i != at && !picked.contains(i));
        Box::new(
            std::iter::once(at)
                .chain(ranked.into_iter().map(|(i, _)| i))
                .chain(rest)
                .map(|i| &self.items[i]),
        )
    }
}
impl std::ops::Deref for Catalog {
    type Target = [Item];
    fn deref(&self) -> &[Item] {
        &self.items
    }
}
pub struct Scan {
    pub items: Vec<Item>,
    pub probes: Probes,
    pub nfos: Nfos,
    pub probed: usize,
    // NFO files opened and parsed.
    pub nfo_read: usize,
    pub unreadable: usize,
}
// Probe only files whose (path, size, mtime) is not in `cache`, and parse
// only NFOs whose (path, size, mtime) is not in `nfos`. A root that cannot be
// listed, such as a mount that is not ready, keeps its items from `prev` and
// its cache entries. A readable empty root has no items.
pub fn scan(
    movies: &[PathBuf],
    shows: &[PathBuf],
    cache: &Probes,
    nfos: &Nfos,
    prev: &[Item],
    imported: &Imported,
) -> Scan {
    let mut out = Scan {
        items: vec![],
        probes: Probes::new(),
        nfos: Nfos::new(),
        probed: 0,
        nfo_read: 0,
        unreadable: 0,
    };
    let ctx = Context {
        imported,
        nfos,
        fresh: Default::default(),
        read: Default::default(),
    };
    // First position of each key, so folder lookups stay O(1).
    let mut index = Map::new();
    let push = |out: &mut Scan, index: &mut Map<String, usize>, it: Item| {
        index.entry(it.key.clone()).or_insert(out.items.len());
        out.items.push(it)
    };
    for (roots, tv) in [(movies, false), (shows, true)] {
        for root in roots {
            let meta = root.symlink_metadata();
            // A root that is a symlink or a file is never indexed.
            if meta.as_ref().is_ok_and(|m| !m.is_dir()) {
                continue;
            }
            let (mut dirs, mut media) = (Map::new(), vec![]);
            let found = meta.ok().and_then(|_| root.canonicalize().ok());
            let Some(root) = found.filter(|r| walk(r, &mut dirs, &mut media)) else {
                out.unreadable += 1;
                if let Some(root) = canonical(root) {
                    for it in prev.iter().filter(|i| i.root == root) {
                        let mut copy = it.clone();
                        if let Some((genres, entries)) = copy.original_genres.take() {
                            copy.data["Genres"] = genres;
                            copy.data["GenreItems"] = entries;
                        }
                        push(&mut out, &mut index, copy)
                    }
                    let kept = cache.iter().filter(|(p, _)| p.starts_with(&root));
                    out.probes.extend(kept.map(|(p, c)| (p.clone(), c.clone())));
                    let kept = nfos.iter().filter(|(p, _)| p.starts_with(&root));
                    let mut fresh = ctx.fresh.lock().unwrap();
                    fresh.extend(kept.map(|(p, c)| (p.clone(), c.clone())));
                }
                continue;
            };
            let root = &root;
            let lib = key(root);
            let mut view = build(root, root, "CollectionFolder", "", &dirs, None, &ctx);
            view.data["CollectionType"] = json!(if tv { "tvshows" } else { "movies" });
            let at = out.items.len();
            push(&mut out, &mut index, view);
            let kind = if tv { "Episode" } else { "Movie" };
            let built = parallel(&media, |(p, meta)| {
                let (probe, fresh) = probe(root, p, meta, cache);
                let it = build(root, p, kind, &lib, &dirs, Some((meta, &probe)), &ctx);
                (it, probe, fresh)
            });
            for ((p, _), (mut it, probe, fresh)) in media.iter().zip(built) {
                out.probed += usize::from(fresh);
                out.probes.insert(p.clone(), probe);
                it.data["LibraryId"] = json!(lib);
                if tv {
                    let dir = p.parent().unwrap();
                    let rel = p.strip_prefix(root).unwrap();
                    // An episode directly under the root has no series folder.
                    if rel.components().count() < 2 {
                        continue;
                    }
                    let series = root.join(rel.iter().next().unwrap());
                    let sid = key(&series);
                    if it.data["ParentIndexNumber"].is_null() {
                        let season = dir
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase();
                        it.data["ParentIndexNumber"] = json!(
                            season
                                .strip_prefix("season")
                                .and_then(|n| n.trim().parse::<u32>().ok())
                                .unwrap_or(1)
                        );
                    }
                    for (d, kind, parent) in [
                        (&*series, "Series", lib.clone()),
                        (dir, "Season", sid.clone()),
                    ] {
                        let sk = if kind == "Season" {
                            hash(&format!("{sid}/{}", it.data["ParentIndexNumber"]))[..32]
                                .to_owned()
                        } else {
                            sid.clone()
                        };
                        if !index.contains_key(&sk) {
                            let mut folder = build(root, d, kind, &parent, &dirs, None, &ctx);
                            folder.key = sk.clone();
                            folder.data["Id"] = json!(sk);
                            folder.data["LibraryId"] = json!(lib);
                            if kind == "Season" {
                                folder.data["SeriesId"] = json!(sid);
                                folder.data["IndexNumber"] = it.data["ParentIndexNumber"].clone();
                                if let Some(n) = folder.data["IndexNumber"].as_u64()
                                    && folder
                                        .images
                                        .get("Primary")
                                        .is_none_or(|p| !p.starts_with(root) || d == &*series)
                                    && let Some(file) = season_poster(&series, n, &dirs)
                                {
                                    let tag = image_tag(&file);
                                    if let Some(ratio) = aspect(root, &imported.art, &file) {
                                        folder.data["PrimaryImageAspectRatio"] = json!(ratio);
                                    }
                                    folder.data["ImageTags"]["Primary"] = json!(tag);
                                    if let Some(hashes) =
                                        folder.data["ImageBlurHashes"].as_object_mut()
                                    {
                                        hashes.remove("Primary");
                                        if hashes.is_empty() {
                                            folder
                                                .data
                                                .as_object_mut()
                                                .unwrap()
                                                .remove("ImageBlurHashes");
                                        }
                                    }
                                    folder.images.insert("Primary".into(), file);
                                }
                                folder.restrict(&out.items[index[&sid]]);
                            }
                            push(&mut out, &mut index, folder)
                        }
                        let folder = &out.items[index[&sk]];
                        if kind == "Series" {
                            it.data["SeriesId"] = json!(sid);
                            it.data["SeriesName"] = folder.data["Name"].clone()
                        } else {
                            it.restrict(folder);
                            it.data["SeasonId"] = json!(sk);
                            it.data["ParentId"] = json!(sk)
                        }
                    }
                    // Players fall back to the series backdrop. Link it only when
                    // every user who may see the episode may also see the series.
                    let series = &out.items[index[&sid]];
                    let backdrops = &series.data["BackdropImageTags"];
                    if backdrops.as_array().is_some_and(|b| !b.is_empty())
                        && strictness(series.rating) <= strictness(it.rating)
                    {
                        it.data["ParentBackdropItemId"] = json!(sid);
                        it.data["ParentBackdropImageTags"] = backdrops.clone();
                        let hashes = &series.data["ImageBlurHashes"]["Backdrop"];
                        for (tag, hash) in hashes.as_object().into_iter().flatten() {
                            it.data["ImageBlurHashes"]["Backdrop"][tag.as_str()] = hash.clone();
                        }
                    }
                }
                push(&mut out, &mut index, it)
            }
            cover(&mut out.items[at..], root, &imported.art);
        }
    }
    out.nfos = ctx.fresh.into_inner().unwrap();
    out.nfo_read = ctx.read.into_inner();
    out
}
// `items` is a library view, then its titles. A view without its own artwork
// borrows it from the first title with score 0 (G, TV-G, TV-Y), preferring a
// backdrop for the wide tile. Every user sees the view, so 0 is the strictest
// cap a user can have. Artwork of an unrated or higher-rated title is never used.
fn cover(items: &mut [Item], root: &Path, art: &Path) {
    let Some((view, titles)) = items.split_first_mut() else {
        return;
    };
    let pick = titles
        .iter()
        .filter(|i| matches!(i.kind(), "Movie" | "Series"))
        .filter(|i| matches!(i.rating, Rating::Known(0)))
        .filter_map(|i| {
            let from = ["Backdrop", "Primary"]
                .into_iter()
                .find(|l| i.images.contains_key(*l))?;
            Some((i, from))
        })
        .min_by_key(|(_, from)| *from != "Backdrop");
    let Some((pick, from)) = pick else {
        return;
    };
    let (file, tag) = (&pick.images[from], &pick.data["ImageTags"][from]);
    let hash = &pick.data["ImageBlurHashes"][from][tag.as_str().unwrap_or("")];
    for label in ["Primary", "Backdrop"] {
        if view.images.contains_key(label) || (label == "Backdrop" && from != "Backdrop") {
            continue;
        }
        view.images.insert(label.into(), file.clone());
        view.data["ImageTags"][label] = tag.clone();
        if let (Some(t), false) = (tag.as_str(), hash.is_null()) {
            view.data["ImageBlurHashes"][label][t] = hash.clone();
        }
        if label == "Backdrop" {
            view.data["BackdropImageTags"] = json!([tag]);
        } else if let Some(ratio) = aspect(root, art, file) {
            view.data["PrimaryImageAspectRatio"] = json!(ratio);
        }
    }
}
// Bump when probe output changes so old entries are discarded.
const CACHE_VERSION: u32 = 1;
#[derive(Serialize, Deserialize)]
struct Cache<I, P, N> {
    version: u32,
    items: I,
    probes: P,
    // Absent from caches written before NFO caching.
    #[serde(default)]
    nfos: N,
}
pub fn cache_path(state: &Path) -> PathBuf {
    let mut path = state.as_os_str().to_owned();
    path.push(".library");
    path.into()
}
// A missing, corrupt or older cache yields nothing, and the next scan rebuilds it.
// Items load only if their root is a configured root, canonicalized now.
// Probes are keyed by path and stat, so they stay valid across root changes.
pub fn load(cfg: &Config) -> (Vec<Item>, Probes, Nfos) {
    let Some(cache) = fs::read(cache_path(&cfg.state))
        .ok()
        .and_then(|b| serde_json::from_slice::<Cache<Vec<Item>, Probes, Nfos>>(&b).ok())
        .filter(|c| c.version == CACHE_VERSION)
    else {
        return Default::default();
    };
    let roots = cfg
        .movies
        .iter()
        .chain(&cfg.shows)
        .filter_map(|r| canonical(r))
        .collect::<Vec<_>>();
    let items = cache
        .items
        .into_iter()
        .filter(|i| roots.contains(&i.root) && i.path.starts_with(&i.root))
        .collect();
    (items, cache.probes, cache.nfos)
}
// Write to a private temporary file, then rename over the cache.
pub fn save(cfg: &Config, scan: &Scan) -> std::io::Result<()> {
    let cache = Cache {
        version: CACHE_VERSION,
        items: &scan.items,
        probes: &scan.probes,
        nfos: &scan.nfos,
    };
    write_private(&cache_path(&cfg.state), &serde_json::to_vec(&cache)?)
}
// Atomic 0600 write: a private temporary file renamed over `path`.
pub fn write_private(path: &Path, body: &[u8]) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}", id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let res = file
        .write_all(body)
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&tmp, path));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}
fn prop<'a>(obj: &'a V, name: &str) -> Option<&'a V> {
    obj.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}
fn negotiate(item: &V, r: &Call) -> Option<V> {
    let b = &r.body;
    if prop(b, "EnableDirectPlay").is_some_and(|v| v != true)
        || r.q
            .get("enabledirectplay")
            .is_some_and(|s| !s.eq_ignore_ascii_case("true") && s != "1")
    {
        return None;
    }
    let mut source = item["MediaSources"][0].clone();
    if (!r.get("mediasourceid").is_empty() && source["Id"] != r.get("mediasourceid"))
        || prop(b, "MediaSourceId")
            .and_then(V::as_str)
            .is_some_and(|v| !v.is_empty() && source["Id"] != v)
    {
        return None;
    }
    let streams = source["MediaStreams"].as_array()?;
    // A requested stream index. `None` when absent or negative; a malformed index fails.
    let requested = |index: &str| -> Option<Option<i64>> {
        let n = match r.q.get(index) {
            Some(v) => Some(v.parse::<i64>().ok()?),
            None => match prop(b, index).filter(|v| !v.is_null()) {
                Some(v) => Some(v.as_i64()?),
                None => None,
            },
        };
        Some(n.filter(|n| *n >= 0))
    };
    let of = |kind: &'static str| streams.iter().filter(move |s| s["Type"] == kind);
    let video = match requested("videostreamindex")? {
        Some(n) => Some(of("Video").find(|s| s["Index"] == n)?),
        None => of("Video").next(),
    };
    let codec = |s: Option<&V>| s.and_then(|v| v["Codec"].as_str()).unwrap_or("").to_owned();
    let vc = codec(video);
    let accepts = |list: &str, v: &str| {
        list.is_empty() || list.split(',').any(|x| x.trim().eq_ignore_ascii_case(v))
    };
    // Dolby Vision without a compatible base layer needs a client that names a
    // Dolby Vision codec, or VideoRangeType DOVI in a codec profile condition.
    let range = video
        .and_then(|v| v["VideoRangeType"].as_str())
        .unwrap_or("");
    let dv_only = range == "DOVI";
    let dv_names: &[&str] = match vc.as_str() {
        "hevc" => &["dvh1", "dvhe"],
        "h264" => &["dva1", "dvav"],
        _ => &[],
    };
    let query_profile =
        r.q.get("deviceprofile")
            .and_then(|v| serde_json::from_str::<V>(v).ok());
    let profiles = [prop(b, "deviceprofile"), query_profile.as_ref()];
    let dovi_condition = profiles
        .iter()
        .flatten()
        .filter_map(|v| prop(v, "codecprofiles")?.as_array())
        .flatten()
        .filter_map(|c| prop(c, "conditions")?.as_array())
        .flatten()
        .any(|c| {
            let text = |k| prop(c, k).and_then(V::as_str).unwrap_or("");
            text("property").eq_ignore_ascii_case("VideoRangeType")
                && matches!(text("condition"), "Equals" | "EqualsAny")
                && text("value")
                    .split('|')
                    .any(|v| v.trim().eq_ignore_ascii_case("DOVI"))
        });
    let video_ok = |list: &str| {
        let dv = range.starts_with("DOVI") && dv_names.iter().any(|n| accepts(list, n));
        if dv_only && !list.is_empty() && !dovi_condition {
            return dv;
        }
        dv || accepts(list, &vc)
    };
    let container = source["Container"].as_str()?;
    if !accepts(r.get("container"), container) || !video_ok(r.get("videocodec")) {
        return None;
    }
    for (q, field) in [("maxwidth", "Width"), ("maxheight", "Height")] {
        if let Some(v) = r.q.get(q)
            && video?[field].as_u64()? > v.parse::<u64>().ok()?
        {
            return None;
        }
    }
    if let Some(max) = r.q.get("maxstreamingbitrate")
        && source["Bitrate"].as_u64()? > max.parse::<u64>().ok()?
    {
        return None;
    }
    if let Some(max) = prop(b, "maxstreamingbitrate").filter(|v| !v.is_null())
        && source["Bitrate"].as_u64()? > max.as_u64()?
    {
        return None;
    }
    // A sloppy client may send a malformed or empty profile. Only a
    // DirectPlayProfiles list constrains direct play.
    let lists = profiles
        .into_iter()
        .flatten()
        .filter_map(|v| prop(v, "directplayprofiles")?.as_array())
        .collect::<Vec<_>>();
    // Every profile list must hold one entry for the container, video and this audio codec.
    let playable = |ac: &str| {
        accepts(r.get("audiocodec"), ac)
            && lists.iter().all(|list| {
                list.iter().any(|p| {
                    let matches = |name, value: &str| {
                        prop(p, name).is_none_or(|s| {
                            s.is_null() || s.as_str().is_some_and(|l| accepts(l, value))
                        })
                    };
                    p.is_object()
                        && matches("type", "Video")
                        && matches("container", container)
                        && prop(p, "videocodec")
                            .is_none_or(|s| s.is_null() || s.as_str().is_some_and(video_ok))
                        && matches("audiocodec", ac)
                })
            })
    };
    // A malformed channel cap fits no audio stream.
    let channels = r.q.get("maxaudiochannels").map(|v| v.parse::<u64>().ok());
    let fits = |s: &V| {
        playable(s["Codec"].as_str().unwrap_or(""))
            && channels.is_none_or(|max| {
                max.is_some_and(|max| s["Channels"].as_u64().is_some_and(|n| n <= max))
            })
    };
    // A requested audio stream must fit. Otherwise take the first that fits,
    // so a client that cannot play track 0 still plays a later track. Commentary
    // never stands in for a film track the client cannot play.
    let audio = match requested("audiostreamindex")? {
        Some(n) => Some(of("Audio").find(|s| s["Index"] == n).filter(|s| fits(s))?),
        None if of("Audio").next().is_none() => playable("").then_some(None)?,
        None => Some(main_audio(streams).find(|s| fits(s))?),
    };
    let idx = audio.map(|s| s["Index"].clone());
    source["DefaultAudioStreamIndex"] = json!(idx);
    Some(source)
}
// Bytes per file read. The 4 KiB default cost a thread hop per read and capped
// one stream near 3 Gbps; larger than this only adds memory per stream.
const CHUNK: usize = 256 << 10;
async fn stream(it: &Item, r: &Call) -> Result {
    let mut file = tokio::fs::File::from_std(open(&it.root, &it.path)?);
    let meta = file.metadata().await.map_err(|_| ERR)?;
    let len = meta.len();
    use std::os::unix::fs::MetadataExt;
    let etag = format!(
        "\"{:x}-{:x}-{:x}-{:x}\"",
        meta.ino(),
        len,
        meta.mtime(),
        meta.mtime_nsec()
    );
    let mut response = Response::builder()
        .header("etag", &etag)
        .header("accept-ranges", "bytes")
        .header(
            "content-type",
            mime_guess::from_path(&it.path)
                .first_or_octet_stream()
                .as_ref(),
        );
    let mut count = len;
    if r.h.contains_key("range") && (!r.h.contains_key("if-range") || r.header("if-range") == etag)
    {
        let parse = || {
            let (left, right) = r.header("range").strip_prefix("bytes=")?.split_once('-')?;
            if r.h.get_all("range").iter().count() != 1
                || !left
                    .bytes()
                    .chain(right.bytes())
                    .all(|c| c.is_ascii_digit())
            {
                return None;
            }
            let end = len.checked_sub(1)?;
            let (a, b) = if left.is_empty() {
                (len.saturating_sub(right.parse().ok()?), end)
            } else {
                (
                    left.parse().ok()?,
                    if right.is_empty() {
                        end
                    } else {
                        end.min(right.parse().ok()?)
                    },
                )
            };
            (a <= b).then_some((a, b))
        };
        let Some((a, b)) = parse() else {
            return Ok(response
                .status(416)
                .header("content-range", format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap());
        };
        file.seek(std::io::SeekFrom::Start(a))
            .await
            .map_err(|_| ERR)?;
        count = b - a + 1;
        response = response
            .status(206)
            .header("content-range", format!("bytes {a}-{b}/{len}"))
    }
    Ok(response
        .header("content-length", count)
        .body(Body::from_stream(ReaderStream::with_capacity(
            file.take(count),
            CHUNK,
        )))
        .unwrap())
}
// Artwork work is bounded: a few decodes at once, output never larger than the
// source or ART_MAX on a side, and recent results kept within a byte budget.
pub(crate) const ART_JOBS: usize = 4;
const ART_MAX: u32 = 1920;
const ART_CACHE: usize = 32 << 20;
const ART_ENTRIES: usize = 2048;
// Resized artwork kept on disk across restarts.
const THUMB_CACHE: u64 = 256 << 20;
// Quality 78 for thumbnails (<= 600px wide) cuts poster bytes substantially
// while keeping hero backdrops (> 600px wide) at 82.
const THUMB_JPEG_QUALITY: u8 = 78;
const HERO_JPEG_QUALITY: u8 = 82;
const THUMB_MAX_WIDTH: u32 = 600;
type FlightResult = std::result::Result<(&'static str, Bytes), Code>;
type InFlight = Arc<Mutex<Map<String, tokio::sync::watch::Receiver<Option<FlightResult>>>>>;
struct FlightGuard {
    inflight: InFlight,
    key: String,
    tx: tokio::sync::watch::Sender<Option<FlightResult>>,
    done: bool,
}
impl FlightGuard {
    fn finish(mut self, res: FlightResult) {
        self.done = true;
        self.inflight.lock().unwrap().remove(&self.key);
        let _ = self.tx.send(Some(res));
    }
}
impl Drop for FlightGuard {
    fn drop(&mut self) {
        if !self.done {
            self.inflight.lock().unwrap().remove(&self.key);
        }
    }
}
enum Flight {
    Hit(Response),
    Wait(tokio::sync::watch::Receiver<Option<FlightResult>>),
    Lead(FlightGuard),
}
async fn wait_flight(mut rx: tokio::sync::watch::Receiver<Option<FlightResult>>) -> Option<Result> {
    loop {
        if let Some(res) = rx.borrow_and_update().clone() {
            return Some(res.map(|(mime, data)| ([("content-type", mime)], data).into_response()));
        }
        if rx.changed().await.is_err() {
            return None;
        }
    }
}
pub struct Art {
    jobs: Arc<tokio::sync::Semaphore>,
    cache: Arc<Mutex<ArtCache>>,
    inflight: InFlight,
    disk: Option<Arc<Thumbs>>,
    #[cfg(test)]
    pub(crate) decodes: std::sync::atomic::AtomicUsize,
    // Tests hold this to keep a decode running.
    #[cfg(test)]
    pub(crate) gate: Arc<tokio::sync::Mutex<()>>,
}
impl Art {
    pub fn new(state: &Path) -> Self {
        let disk = Thumbs::open(thumb_dir(state), THUMB_CACHE);
        Self {
            jobs: Arc::new(tokio::sync::Semaphore::new(ART_JOBS)),
            cache: Default::default(),
            inflight: Default::default(),
            disk,
            #[cfg(test)]
            decodes: Default::default(),
            #[cfg(test)]
            gate: Default::default(),
        }
    }
    fn enter_flight(&self, k: &str) -> Flight {
        let guard = {
            let mut map = self.inflight.lock().unwrap();
            if let Some(rx) = map.get(k) {
                return Flight::Wait(rx.clone());
            }
            let (tx, rx) = tokio::sync::watch::channel(None);
            map.insert(k.to_owned(), rx);
            FlightGuard {
                inflight: self.inflight.clone(),
                key: k.to_owned(),
                tx,
                done: false,
            }
        };
        if let Some((mime, data)) = self.cache.lock().unwrap().get_raw(k) {
            guard.finish(Ok((mime, data.clone())));
            return Flight::Hit(([("content-type", mime)], data).into_response());
        }
        Flight::Lead(guard)
    }
}
// Four decodes at these limits stay well inside a 512 MiB service memory cap.
fn art_reader<R: std::io::BufRead + std::io::Seek>(src: R) -> Option<image::ImageReader<R>> {
    let mut reader = image::ImageReader::new(src).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 << 20);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    Some(reader)
}
#[derive(Default)]
struct ArtCache {
    entries: Map<String, (u64, &'static str, Bytes)>,
    bytes: usize,
    tick: u64,
}
impl ArtCache {
    fn get_raw(&mut self, k: &str) -> Option<(&'static str, Bytes)> {
        self.tick += 1;
        let entry = self.entries.get_mut(k)?;
        entry.0 = self.tick;
        Some((entry.1, entry.2.clone()))
    }
    fn get(&mut self, k: &str) -> Option<Response> {
        let (mime, data) = self.get_raw(k)?;
        Some(([("content-type", mime)], data).into_response())
    }
    // Evict least recently used entries until the budget holds.
    fn put(&mut self, k: String, mime: &'static str, data: Bytes) {
        if data.len() > ART_CACHE {
            return;
        }
        self.tick += 1;
        self.bytes += data.len();
        if let Some(old) = self.entries.insert(k, (self.tick, mime, data)) {
            self.bytes -= old.2.len();
        }
        while self.bytes > ART_CACHE || self.entries.len() > ART_ENTRIES {
            let Some(lru) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.0)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.bytes -= self.entries.remove(&lru).map_or(0, |e| e.2.len());
        }
    }
}
// Files named by a hash of the source version, size and format. Reads never
// follow a symlink. Writes are atomic and 0600, and recount and evict the
// oldest files by mtime only when the byte cap may be exceeded.
pub(crate) struct Thumbs {
    dir: PathBuf,
    pub(crate) cap: std::sync::atomic::AtomicU64,
    // Bytes on disk, counted on the first write.
    used: Mutex<Option<u64>>,
}
impl Thumbs {
    // A private directory under the state directory. A path that is not a
    // directory, such as a symlink, disables the disk cache.
    fn open(dir: PathBuf, cap: u64) -> Option<Arc<Self>> {
        use std::os::unix::fs::DirBuilderExt;
        let _ = fs::DirBuilder::new().mode(0o700).create(&dir);
        let dir = dir
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
            .then(|| dir.canonicalize().ok())??;
        Some(Arc::new(Thumbs {
            dir,
            cap: cap.into(),
            used: Default::default(),
        }))
    }
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut data = vec![];
        std::io::Read::read_to_end(&mut open(&self.dir, &self.dir.join(name)).ok()?, &mut data)
            .ok()?;
        Some(data)
    }
    fn get(&self, name: &str) -> Option<(&'static str, Bytes)> {
        let data = self.read(name)?;
        let mime = match image::guess_format(&data).ok()? {
            image::ImageFormat::Png => "image/png",
            image::ImageFormat::WebP => "image/webp",
            image::ImageFormat::Jpeg => "image/jpeg",
            _ => return None,
        };
        Some((mime, data.into()))
    }
    fn put(&self, name: &str, data: &[u8]) {
        if write_private(&self.dir.join(name), data).is_err() {
            return;
        }
        let cap = self.cap.load(std::sync::atomic::Ordering::Relaxed);
        let mut used = self.used.lock().unwrap();
        let total = match *used {
            Some(n) => n + data.len() as u64,
            None => self.evict(u64::MAX),
        };
        // Evict to 90% so steady-state misses do not rescan the directory each time.
        *used = Some(if total > cap {
            self.evict(cap - cap / 10)
        } else {
            total
        });
    }
    // Remove the oldest regular files until at most `cap` bytes remain.
    fn evict(&self, cap: u64) -> u64 {
        let mut files = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                Some((m.modified().ok()?, e.path(), m.len()))
            })
            .collect::<Vec<_>>();
        let mut total = files.iter().map(|f| f.2).sum::<u64>();
        files.sort();
        for (_, path, len) in files {
            if total <= cap {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total -= len
            }
        }
        total
    }
}
// Embedded text subtitles as WebVTT. One pass over a file converts every text
// track. Results live in the subtitle cache under the state directory, named
// by a hash of the file version and stream index, never beside the media.
// A few files are read at once, and requests for one file share one pass.
const SUB_JOBS: usize = 2;
const SUB_CACHE: u64 = 64 << 20;
pub struct Subs {
    jobs: Arc<tokio::sync::Semaphore>,
    reading: Reading,
    disk: Option<Arc<Thumbs>>,
    // Passes started. Tests hold `gate` to keep passes running.
    #[cfg(test)]
    pub(crate) passes: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    pub(crate) gate: Arc<tokio::sync::Mutex<()>>,
}
type Reading = Arc<Mutex<Map<String, Arc<tokio::sync::Mutex<()>>>>>;
// Removes its own lock from `reading`, even if the request is abandoned.
struct Held(Reading, String, Arc<tokio::sync::Mutex<()>>);
impl Drop for Held {
    fn drop(&mut self) {
        let mut reading = self.0.lock().unwrap();
        if reading
            .get(&self.1)
            .is_some_and(|l| Arc::ptr_eq(l, &self.2))
        {
            reading.remove(&self.1);
        }
    }
}
impl Subs {
    pub fn new(state: &Path) -> Self {
        Self {
            jobs: Arc::new(tokio::sync::Semaphore::new(SUB_JOBS)),
            reading: Default::default(),
            disk: Thumbs::open(subtitle_dir(state), SUB_CACHE),
            #[cfg(test)]
            passes: Default::default(),
            #[cfg(test)]
            gate: Default::default(),
        }
    }
    async fn cached(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(disk) = self.disk.clone() else {
            return Ok(None);
        };
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || disk.read(&name))
            .await
            .map_err(|_| ERR)
    }
    async fn vtt(&self, item: &Item, index: usize) -> Result<Vec<u8>> {
        use std::os::unix::fs::MetadataExt;
        let matroska = match ext(&item.path).as_str() {
            "mkv" | "webm" => true,
            "mp4" | "m4v" | "mov" => false,
            _ => return Err(MISS),
        };
        let (root, path) = (item.root.clone(), item.path.clone());
        let (file, m) = tokio::task::spawn_blocking(move || {
            let file = open(&root, &path)?;
            let m = file.metadata().map_err(|_| MISS)?;
            Ok::<_, Code>((file, m))
        })
        .await
        .map_err(|_| ERR)??;
        // Path, device, inode, size and mtime name the file version.
        let version = hash(&format!(
            "sub-v1\n{}\n{}.{}\n{}\n{}.{}",
            item.path.display(),
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec()
        ))[..32]
            .to_owned();
        let name = move |i: usize| format!("{version}-{i}.vtt");
        if let Some(hit) = self.cached(&name(index)).await? {
            return Ok(hit);
        }
        let key = name(usize::MAX);
        let lock = self
            .reading
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_default()
            .clone();
        let guard = lock.clone().lock_owned().await;
        let held = Held(self.reading.clone(), key, lock);
        // The pass that held the lock may have cached this stream.
        if let Some(hit) = self.cached(&name(index)).await? {
            return Ok(hit);
        }
        let permit = self.jobs.clone().acquire_owned().await.map_err(|_| ERR)?;
        let disk = self.disk.clone();
        #[cfg(test)]
        let (passes, gate) = (self.passes.clone(), self.gate.clone());
        // The pass keeps the file lock until its results are cached, even if
        // the request that started it is abandoned.
        tokio::task::spawn_blocking(move || {
            let (_permit, _guard, _held) = (permit, guard, held);
            #[cfg(test)]
            {
                passes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(gate.blocking_lock());
            }
            let tracks = subtitle::extract(&file, m.len(), matroska).ok_or(MISS)?;
            let mut want = None;
            for (i, vtt) in tracks {
                if let Some(disk) = &disk {
                    disk.put(&name(i), vtt.as_bytes())
                }
                if i == index {
                    want = Some(vtt.into_bytes())
                }
            }
            want.ok_or(MISS)
        })
        .await
        .map_err(|_| ERR)?
    }
}
// Transparency always survives: a transparent image asked for as JPEG becomes
// PNG, and PNG and WebP keep alpha. Opaque images drop the alpha channel.
// Returns the bytes and their MIME type.
fn art_encode(
    img: image::DynamicImage,
    format: image::ImageFormat,
) -> Result<(Vec<u8>, &'static str)> {
    let alpha = transparent(&img);
    let (format, mime) = match format {
        image::ImageFormat::Jpeg if alpha => art_format("png"),
        image::ImageFormat::WebP => art_format("webp"),
        image::ImageFormat::Png => art_format("png"),
        _ => art_format("jpg"),
    };
    let mut buf = std::io::Cursor::new(vec![]);
    match format {
        // Quality 78 for thumbnails (<= 600px wide), 82 for hero backdrops (> 600px).
        image::ImageFormat::Jpeg => {
            let quality = if img.width() <= THUMB_MAX_WIDTH {
                THUMB_JPEG_QUALITY
            } else {
                HERO_JPEG_QUALITY
            };
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality)
                .encode_image(&img.into_rgb8())
        }
        _ if alpha => img.into_rgba8().write_to(&mut buf, format),
        _ => img.into_rgb8().write_to(&mut buf, format),
    }
    .map_err(|_| ERR)?;
    Ok((buf.into_inner(), mime))
}
// Any pixel not fully opaque, read in place. Blocks of 64 pixels fold their
// alpha so the scan vectorizes and still stops at the first transparent block.
fn transparent(img: &image::DynamicImage) -> bool {
    use image::DynamicImage::*;
    match img {
        ImageRgba8(b) => {
            let (blocks, rest) = b.as_raw().as_chunks::<256>();
            blocks
                .iter()
                .any(|blk| blk.as_chunks::<4>().0.iter().fold(255, |a, p| a & p[3]) < 255)
                || rest.as_chunks::<4>().0.iter().any(|p| p[3] < 255)
        }
        ImageLumaA8(b) => b.as_raw().as_chunks::<2>().0.iter().any(|p| p[1] < 255),
        ImageRgba16(b) => b
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] < u16::MAX),
        ImageLumaA16(b) => b
            .as_raw()
            .as_chunks::<2>()
            .0
            .iter()
            .any(|p| p[1] < u16::MAX),
        ImageRgba32F(b) => b.as_raw().as_chunks::<4>().0.iter().any(|p| p[3] < 1.),
        _ => false,
    }
}
fn art_format(name: &str) -> (image::ImageFormat, &'static str) {
    use image::ImageFormat::*;
    match name {
        "png" => (Png, "image/png"),
        "webp" => (WebP, "image/webp"),
        _ => (Jpeg, "image/jpeg"),
    }
}
impl Art {
    // A result kept in memory, else on disk.
    pub(crate) async fn cached(&self, k: &str) -> Result<Option<Response>> {
        if let Some(hit) = self.cache.lock().unwrap().get(k) {
            return Ok(Some(hit));
        }
        let Some(disk) = self.disk.clone() else {
            return Ok(None);
        };
        let (name, cache) = (k.to_owned(), self.cache.clone());
        let hit = tokio::task::spawn_blocking(move || {
            let (mime, data) = disk.get(&name)?;
            cache.lock().unwrap().put(name, mime, data.clone());
            Some((mime, data))
        })
        .await
        .map_err(|_| ERR)?;
        Ok(hit.map(|(mime, data)| ([("content-type", mime)], data).into_response()))
    }
    // Decode untrusted image bytes under the shared limits and permits, fit
    // them in `w` x `h` without upscaling, and cache the result as `k`.
    // Bytes that are not a supported image fail; they are never passed on.
    // Concurrent requests for the same key coalesce into one decode.
    #[cfg(feature = "live-tv")]
    pub(crate) async fn logo(&self, k: String, data: Bytes, w: u32, h: u32, fmt: &str) -> Result {
        let (format, _) = art_format(fmt);
        let guard = loop {
            match self.enter_flight(&k) {
                Flight::Hit(res) => return Ok(res),
                Flight::Wait(rx) => {
                    if let Some(res) = wait_flight(rx).await {
                        return res;
                    }
                }
                Flight::Lead(guard) => break guard,
            }
        };
        let permit = self.jobs.clone().acquire_owned().await.map_err(|_| ERR)?;
        if let Some((hit_mime, hit_data)) = self.cache.lock().unwrap().get_raw(&k) {
            guard.finish(Ok((hit_mime, hit_data.clone())));
            return Ok(([("content-type", hit_mime)], hit_data).into_response());
        }
        #[cfg(test)]
        self.decodes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (cache, disk) = (self.cache.clone(), self.disk.clone());
        let (mime, data) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let res: Result<(&'static str, Bytes)> = (|| {
                let img = art_reader(std::io::Cursor::new(data))
                    .ok_or(MISS)?
                    .decode()
                    .map_err(|_| MISS)?;
                let img = if img.width() > w || img.height() > h {
                    img.resize(w, h, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let (encoded, mime) = art_encode(img, format)?;
                let encoded = Bytes::from(encoded);
                cache.lock().unwrap().put(k.clone(), mime, encoded.clone());
                if let Some(disk) = disk {
                    disk.put(&k, &encoded)
                }
                Ok((mime, encoded))
            })();
            match &res {
                Ok(done) => guard.finish(Ok(done.clone())),
                Err(code) => guard.finish(Err(*code)),
            }
            res
        })
        .await
        .map_err(|_| ERR)??;
        Ok(([("content-type", mime)], data).into_response())
    }
    async fn serve(
        &self,
        mut file: fs::File,
        path: &Path,
        w: Option<usize>,
        h: Option<usize>,
        fmt: &str,
    ) -> Result {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata().map_err(|_| MISS)?;
        // Requests that must give the same output share a key: no size means
        // the largest, sizes past ART_MAX are ART_MAX, and unknown formats are JPEG.
        let side = |n: Option<usize>| n.unwrap_or(usize::MAX).clamp(1, ART_MAX as usize);
        let (w, h) = (Some(side(w)), Some(side(h)));
        let out = (!fmt.is_empty()).then(|| art_format(fmt));
        // The source path, size and mtime name its version: a replaced file
        // never reuses an entry. Cached results skip even the header read.
        // Version 3 drops cached output that flattened transparency. PNG
        // output and JPEG sources were never flattened, so they keep version 2.
        let jpeg = matches!(ext(path).as_str(), "jpg" | "jpeg");
        let png = out.is_some_and(|(f, _)| f == image::ImageFormat::Png);
        let k = hash(&format!(
            "v{}\n{}\n{}\n{}.{}\n{w:?}x{h:?}\n{:?}",
            if png || jpeg { 2 } else { 3 },
            path.display(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            out.map(|o| o.1)
        ))[..32]
            .to_owned();
        if let Some(hit) = self.cached(&k).await? {
            return Ok(hit);
        }
        // Read only the header to learn the source size and format.
        let (file, source, (sw, sh)) = tokio::task::spawn_blocking(move || {
            let reader = art_reader(std::io::BufReader::new(file.try_clone().ok()?))?;
            let source = reader.format();
            let dims = reader.into_dimensions().ok()?;
            std::io::Seek::rewind(&mut file).ok()?;
            Some((file, source, dims))
        })
        .await
        .map_err(|_| ERR)?
        .ok_or(MISS)?;
        // Never upscale.
        let fit = |want: Option<usize>, have: u32| {
            want.unwrap_or(usize::MAX)
                .clamp(1, have.clamp(1, ART_MAX) as usize) as u32
        };
        let (tw, th) = (fit(w, sw), fit(h, sh));
        if tw >= sw && th >= sh && out.is_none_or(|(f, _)| Some(f) == source) {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            return Ok((
                [("content-type", mime.to_string())],
                Body::from_stream(ReaderStream::with_capacity(
                    tokio::fs::File::from_std(file),
                    CHUNK,
                )),
            )
                .into_response());
        }
        // Without a requested format, PNG stays PNG and anything else becomes JPEG.
        let (format, _) = out.unwrap_or(art_format(match source {
            Some(image::ImageFormat::Png) => "png",
            _ => "",
        }));
        // Coalesce concurrent requests for the same uncached thumbnail key.
        let guard = loop {
            match self.enter_flight(&k) {
                Flight::Hit(res) => return Ok(res),
                Flight::Wait(rx) => {
                    if let Some(res) = wait_flight(rx).await {
                        return res;
                    }
                }
                Flight::Lead(guard) => break guard,
            }
        };
        let permit = self.jobs.clone().acquire_owned().await.map_err(|_| ERR)?;
        // A request that waited for a permit may find its result ready.
        if let Some((hit_mime, hit_data)) = self.cache.lock().unwrap().get_raw(&k) {
            guard.finish(Ok((hit_mime, hit_data.clone())));
            return Ok(([("content-type", hit_mime)], hit_data).into_response());
        }
        #[cfg(test)]
        self.decodes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        #[cfg(test)]
        let gate = self.gate.clone();
        let (cache, disk) = (self.cache.clone(), self.disk.clone());
        let (mime, data) = tokio::task::spawn_blocking(move || {
            // Hold the permit and single-flight guard until the result is cached
            // in memory and on disk, even if the client disconnects.
            let _permit = permit;
            #[cfg(test)]
            let _held = gate.blocking_lock();
            let res: Result<(&'static str, Bytes)> = (|| {
                let img = art_reader(std::io::BufReader::new(file))
                    .ok_or(MISS)?
                    .decode()
                    .map_err(|_| MISS)?;
                let img = if tw < sw || th < sh {
                    img.resize(tw, th, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let (encoded, mime) = art_encode(img, format)?;
                let encoded = Bytes::from(encoded);
                cache.lock().unwrap().put(k.clone(), mime, encoded.clone());
                if let Some(disk) = disk {
                    disk.put(&k, &encoded)
                }
                Ok((mime, encoded))
            })();
            match &res {
                Ok(done) => guard.finish(Ok(done.clone())),
                Err(code) => guard.finish(Err(*code)),
            }
            res
        })
        .await
        .map_err(|_| ERR)??;
        Ok(([("content-type", mime)], data).into_response())
    }
}
async fn image(a: &App, r: &Call, item: &Item, label: &str) -> Result {
    let file = item.images.get(label).ok_or(MISS)?.clone();
    let checked = open(image_root(&item.root, &a.artwork, &file), &file)?;
    // Jellyfin's fill size may exceed one side of the box, so one side is enough.
    let w = r.num("width").or(r.num("maxwidth")).or(r.num("fillwidth"));
    let h = r
        .num("height")
        .or(r.num("maxheight"))
        .or(r.num("fillheight").filter(|_| w.is_none()));
    let fmt = r.get("format").to_lowercase();
    let mut res = if w.is_none() && h.is_none() && fmt.is_empty() {
        (
            [(
                "content-type",
                mime_guess::from_path(&file)
                    .first_or_octet_stream()
                    .to_string(),
            )],
            Body::from_stream(ReaderStream::with_capacity(
                tokio::fs::File::from_std(checked),
                CHUNK,
            )),
        )
            .into_response()
    } else {
        a.art.serve(checked, &file, w, h, &fmt).await?
    };
    // Only the current tag names this version. Browsers may keep it for a day.
    let tag = r.get("tag");
    if !tag.is_empty() && item.data["ImageTags"][label].as_str() == Some(tag) {
        res.headers_mut().insert(
            "cache-control",
            axum::http::HeaderValue::from_static("private, max-age=86400, immutable"),
        );
    }
    Ok(res)
}
// Native image loaders send no token. The current image tag is the capability:
// only a listing already filtered for the user hands it out. An unknown item or
// a missing or stale tag gets 401, so no caller can probe item IDs.
pub async fn tagged_image(a: &App, r: &Call, k: &str, label: &str) -> Result {
    let all = a.items.read().unwrap().clone();
    let item = all.at(k).map(|i| &all[i]).ok_or(NO)?;
    let tag = r.get("tag").as_bytes();
    let backdrops = match label {
        "Backdrop" => item.data["BackdropImageTags"].as_array(),
        _ => None,
    };
    let held = std::iter::once(&item.data["ImageTags"][label])
        .chain(backdrops.into_iter().flatten())
        .filter_map(V::as_str)
        .fold(subtle::Choice::from(0), |m, t| m | t.as_bytes().ct_eq(tag));
    if tag.is_empty() || !bool::from(held) {
        return Err(NO);
    }
    image(a, r, item, label).await
}
fn cmp_lowercase(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.bytes()
            .map(|c| c.to_ascii_lowercase())
            .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
    } else {
        a.to_lowercase().cmp(&b.to_lowercase())
    }
}
fn cmp_value(a: Option<&V>, b: Option<&V>) -> std::cmp::Ordering {
    match (a.and_then(V::as_u64), b.and_then(V::as_u64)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => cmp_lowercase(
            a.and_then(V::as_str).unwrap_or(""),
            b.and_then(V::as_str).unwrap_or(""),
        ),
    }
}
// Serialize an Item's JSON object with UserData attached without deep-cloning Item.data.
enum UserDataOut<'a> {
    Unwatched(&'a str),
    Custom(V),
}
impl serde::Serialize for UserDataOut<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            Self::Unwatched(key) => {
                let mut map = serializer.serialize_map(Some(5))?;
                map.serialize_entry("Played", &false)?;
                map.serialize_entry("PlaybackPositionTicks", &0u64)?;
                map.serialize_entry("IsFavorite", &false)?;
                map.serialize_entry("PlayCount", &0u32)?;
                map.serialize_entry("Key", key)?;
                map.end()
            }
            Self::Custom(v) => v.serialize(serializer),
        }
    }
}
struct ItemOut<'a> {
    include_chapters: bool,
    data: &'a V,
    user_data: UserDataOut<'a>,
}
impl serde::Serialize for ItemOut<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let Some(obj) = self.data.as_object() else {
            return self.data.serialize(serializer);
        };
        let skip_chapters = !self.include_chapters && obj.contains_key("Chapters");
        let count =
            obj.len() + usize::from(!obj.contains_key("UserData")) - usize::from(skip_chapters);
        let mut map = serializer.serialize_map(Some(count))?;
        for (k, v) in obj {
            if k != "UserData" && !(skip_chapters && k == "Chapters") {
                map.serialize_entry(k, v)?;
            }
        }
        map.serialize_entry("UserData", &self.user_data)?;
        map.end()
    }
}
#[derive(Serialize)]
struct PageOut<'a> {
    #[serde(rename = "Items")]
    items: Vec<ItemOut<'a>>,
    #[serde(rename = "TotalRecordCount")]
    total: usize,
    #[serde(rename = "StartIndex")]
    start: usize,
}
fn ok_json<T: Serialize>(v: &T) -> Result {
    Ok(Json(v).into_response())
}
fn user_data_dto(k: &str, state: &V) -> V {
    let mut d = state.clone();
    d["PlayCount"] = json!(u32::from(d["Played"] == true));
    d["Key"] = json!(k);
    d
}
fn render_items<'a>(
    a: &App,
    uid: &str,
    watch_snapshot: Option<&Map<String, V>>,
    slice: &[&'a Item],
    include_chapters: bool,
) -> Result<Vec<ItemOut<'a>>> {
    if slice.is_empty() {
        return Ok(vec![]);
    }
    if let Some(w) = watch_snapshot {
        return Ok(slice
            .iter()
            .map(|i| ItemOut {
                include_chapters,
                data: &i.data,
                user_data: match w.get(&i.key) {
                    Some(state) => UserDataOut::Custom(user_data_dto(&i.key, state)),
                    None => UserDataOut::Unwatched(&i.key),
                },
            })
            .collect());
    }
    let states: Vec<Option<V>> = {
        let db = a.db.lock().unwrap();
        let w = &db.users.get(uid).ok_or(NO)?.watch;
        slice.iter().map(|i| w.get(&i.key).cloned()).collect()
    };
    Ok(slice
        .iter()
        .zip(states)
        .map(|(i, state)| ItemOut {
            include_chapters,
            data: &i.data,
            user_data: match state {
                Some(state) => UserDataOut::Custom(user_data_dto(&i.key, &state)),
                None => UserDataOut::Unwatched(&i.key),
            },
        })
        .collect())
}
pub async fn route(a: &App, r: &Call, p: &[&str], uid: &str) -> Result {
    let p = match p {
        ["Users", _, rest @ ..] => rest,
        _ => p,
    };
    // Jellyfin's per-type Similar routes share one handler.
    let similar;
    let p = match p {
        ["Shows" | "Movies", k, "Similar"] => {
            similar = ["Items", *k, "Similar"];
            &similar[..]
        }
        _ => p,
    };
    let (cap, live_access) = {
        let db = a.db.lock().unwrap();
        let user = db.users.get(uid).ok_or(NO)?;
        (user.cap, user.live_access())
    };
    // Limit expensive metadata copies to the requested item on playback and polling paths.
    let target = match p {
        [
            "Videos" | "PlayedItems" | "FavoriteItems" | "UserFavoriteItems" | "UserPlayedItems",
            k,
            ..,
        ]
        | ["Items", k, "Images" | "PlaybackInfo" | "Download", ..] => Some(*k),
        ["Sessions", "Playing", ..] => r.item_id(),
        ["Items", k] if !matches!(*k, "Latest" | "Filters" | "Filters2" | "Counts" | "Resume") => {
            Some(*k)
        }
        _ => None,
    };
    // Listings that read the whole catalog. Answer stubs and unknown routes
    // before any catalog work.
    let listing = matches!(
        p,
        ["Items" | "Views" | "UserViews" | "Genres" | "Years"]
            | [
                "Items",
                "Latest" | "Counts" | "Resume" | "Filters" | "Filters2"
            ]
            | ["UserItems", "Resume"]
            | ["Items", _, "Similar"]
            | ["Search", "Hints"]
            | ["Movies", "Recommendations"]
            | ["Shows", "NextUp"]
            | ["Shows", _, "Seasons" | "Episodes"]
    );
    if r.method == "GET" {
        match p {
            ["SyncPlay", "List"] | [.., "SpecialFeatures" | "LocalTrailers"] => {
                return ok(json!([]));
            }
            ["MediaSegments", _] | [.., "ThemeSongs" | "ThemeMedia" | "AdditionalParts"] => {
                return page(vec![], r);
            }
            _ if target.is_none() && !listing => return Err(MISS),
            _ => {}
        }
    }
    // Borrow from a snapshot of the catalog. Copy only items that are returned.
    let all = a.items.read().unwrap().clone();
    let allowed = |i: &Item| {
        i.kind() == "CollectionFolder"
            || cap.is_none_or(|cap| matches!(i.rating, Rating::Known(score) if score <= cap))
    };
    let find = |k: &str| {
        all.at(k)
            .map(|i| &all[i])
            .filter(|i| allowed(i))
            .ok_or(MISS)
    };
    let unwatched = json!({"Played":false,"PlaybackPositionTicks":0,"IsFavorite":false});
    // Jellyfin UserItemDataDto. Stored state stays minimal.
    let user_data = |k: &str, state: &V| {
        let mut d = state.clone();
        d["PlayCount"] = json!(u32::from(d["Played"] == true));
        d["Key"] = json!(k);
        d
    };
    // The original file, under every name clients use.
    let direct = match p {
        ["Items", _, "Download"] => true,
        ["Videos", _, s] => ["stream", "original"].iter().any(|n| {
            s.strip_prefix(n)
                .is_some_and(|x| x.is_empty() || x.starts_with('.'))
        }),
        _ => false,
    };
    match (r.method.as_str(), p) {
        ("GET" | "HEAD", ["Videos" | "Items", k, _]) if direct => {
            let item = find(k)?;
            if item.data["IsFolder"] != false {
                return Err(MISS);
            }
            return stream(item, r).await;
        }
        (
            _,
            [
                "Videos",
                _,
                "master.m3u8" | "main.m3u8" | "hls1" | "live.m3u8",
                ..,
            ],
        ) => {
            return Ok((
                Code::UNSUPPORTED_MEDIA_TYPE,
                Json(json!({"ErrorCode":"NoCompatibleStream"})),
            )
                .into_response());
        }
        ("GET", ["Videos", k, _, "Subtitles", idx, tail @ ..]) => {
            let item = find(k)?;
            let idx = idx.parse().map_err(|_| BAD)?;
            let Some(file) = item.subs.get(&idx) else {
                // An embedded text stream, served as WebVTT whatever the extension.
                let s = &item.data["MediaStreams"][idx];
                if s["IsExternal"] != false || s["DeliveryUrl"].is_null() {
                    return Err(MISS);
                }
                let vtt = a.subs.vtt(item, idx).await?;
                return Ok(([("content-type", "text/vtt; charset=utf-8")], vtt).into_response());
            };
            let mut text = text(&item.root, file)?;
            let vtt = tail.last().is_some_and(|s| s.ends_with("vtt"));
            if vtt && ext(file) == "srt" {
                text = format!(
                    "WEBVTT\n\n{}",
                    text.lines()
                        .map(|l| if l.contains("-->") {
                            l.replace(',', ".")
                        } else {
                            l.to_owned()
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }
            return Ok((
                [(
                    "content-type",
                    if vtt || ext(file) == "vtt" {
                        "text/vtt"
                    } else {
                        "application/x-subrip"
                    },
                )],
                text,
            )
                .into_response());
        }
        ("GET" | "HEAD", ["Items", k, "Images", label, ..]) => {
            return image(a, r, find(k)?, label).await;
        }
        ("POST" | "GET", ["Items", k, "PlaybackInfo"]) => {
            let it = &find(k)?.data;
            if it["IsFolder"] == true {
                return Err(BAD);
            }
            let Some(source) = negotiate(it, r) else {
                return Ok((
                    [("x-incompatible", "1")],
                    Json(json!({"ErrorCode":"NoCompatibleStream","MediaSources":[]})),
                )
                    .into_response());
            };
            return ok(json!({"MediaSources":[source],"PlaySessionId":id()}));
        }
        ("POST", ["Sessions", "Capabilities", "Full"]) => return empty(),
        (
            "POST" | "DELETE",
            [
                "PlayedItems" | "FavoriteItems" | "UserFavoriteItems" | "UserPlayedItems",
                _,
            ]
            | ["Sessions", "Playing", ..],
        ) => {
            let report = p[0] == "Sessions";
            let k = if report {
                r.item_id().ok_or(BAD)?
            } else {
                p[1]
            };
            let item = find(k)?;
            let pos = r.body["PositionTicks"].as_u64();
            let update = |db: &mut auth::Db| {
                let s = db
                    .users
                    .get_mut(uid)
                    .ok_or(NO)?
                    .watch
                    .entry(k.into())
                    .or_insert_with(|| unwatched.clone());
                if report {
                    if let Some(t) = pos {
                        s["PlaybackPositionTicks"] = json!(t);
                        if item.data["RunTimeTicks"]
                            .as_u64()
                            .is_some_and(|d| d > 0 && t >= d - d / 10)
                        {
                            s["Played"] = json!(true);
                            s["PlaybackPositionTicks"] = json!(0)
                        }
                    }
                } else if matches!(p[0], "PlayedItems" | "UserPlayedItems") {
                    s["Played"] = json!(r.method == "POST");
                    s["PlaybackPositionTicks"] = json!(0)
                } else {
                    s["IsFavorite"] = json!(r.method == "POST")
                }
                if report || matches!(p[0], "PlayedItems" | "UserPlayedItems") {
                    s["LastPlayedDate"] = if r.method == "DELETE" {
                        V::Null
                    } else {
                        json!(
                            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
                        )
                    };
                }
                Ok(s.clone())
            };
            let state = if p == ["Sessions", "Playing", "Progress"] {
                auth::progress(a, update)
            } else {
                auth::change(a, update)
            }?;
            if report {
                let mut sessions = a.sessions.lock().unwrap();
                let key = hash(r.token());
                if p.last() == Some(&"Stopped") {
                    sessions.remove(&key);
                } else {
                    let mut session = r.session(uid, r.token());
                    session["NowPlayingItem"] = item.data.clone();
                    session["NowPlayingItem"]["UserData"] = user_data(&item.key, &state);
                    session["PlayState"]["PositionTicks"] = json!(pos);
                    sessions.insert(key, (Instant::now(), session));
                }
                return empty();
            }
            return ok(user_data(k, &state));
        }
        ("GET", _) => {}
        _ => return Err(MISS),
    }

    // Hoist query filter parsing once per request instead of re-parsing per item.
    let query = search::Query::new(r.get("searchterm"));
    // Jellyfin A-Z jumps compare the folded name.
    let starts = search::fold(r.get("namestartswith"));
    let below = search::fold(r.get("namelessthan"));
    let parent = r.get("parentid");
    // Jellyfin searches a whole library for Latest and Next Up, even without Recursive.
    let deep = r.get("recursive").eq_ignore_ascii_case("true")
        || matches!(p, ["Items", "Latest"] | ["Shows", "NextUp"]);
    let types = r.get("includeitemtypes");
    let types_list: Vec<&str> = if types.is_empty() {
        vec![]
    } else {
        types.split(',').collect()
    };
    let latest = p == ["Items", "Latest"];
    // A list query value: comma or pipe separated, empty parts dropped.
    let set = |name: &str| {
        let v = r.get(name);
        (!v.is_empty()).then(|| {
            v.split([',', '|'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_lowercase)
                .collect::<std::collections::HashSet<_>>()
        })
    };
    let (want_genres, want_ratings) = (set("genres"), set("officialratings"));
    // A set without one valid year matches nothing.
    let want_years = set("years").map(|ys| {
        ys.iter()
            .filter_map(|y| y.parse::<u64>().ok())
            .collect::<std::collections::HashSet<_>>()
    });
    // The YYYY-MM-DD of a premiere date bound. A malformed bound matches nothing.
    let bound = |name: &str| {
        let v = r.get(name);
        (!v.is_empty()).then(|| {
            v.get(..10)
                .filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
                .map(str::to_owned)
        })
    };
    let (after, before) = (bound("minpremieredate"), bound("maxpremieredate"));
    let ids_q = r.get("ids");
    let ids_list: Vec<&str> = if ids_q.is_empty() {
        vec![]
    } else {
        ids_q.split(',').collect()
    };
    let is_played_q = r.get("isplayed");
    let is_played = (!is_played_q.is_empty()).then(|| is_played_q.eq_ignore_ascii_case("true"));
    let genre_ids_q = r.get("genreids");
    let genre_ids: Vec<&str> = if genre_ids_q.is_empty() {
        vec![]
    } else {
        genre_ids_q.split(',').collect()
    };
    let series_id = r.get("seriesid");
    let season_id = r.get("seasonid");
    let item_id = r.get("itemid");
    let is_fav_q = r.get("isfavorite");
    let is_favorite = (!is_fav_q.is_empty()).then(|| is_fav_q.eq_ignore_ascii_case("true"));
    let media_q = r.get("mediatypes");
    let media_types: Vec<&str> = if media_q.is_empty() {
        vec![]
    } else {
        media_q.split(',').collect()
    };
    let (mut f_fav, mut f_played, mut f_unplayed, mut f_resumable) = (false, false, false, false);
    let filters_q = r.get("filters");
    if !filters_q.is_empty() {
        for filter in filters_q.split(',') {
            match filter.trim().to_ascii_lowercase().as_str() {
                "isfavorite" | "isfavoriteorlikes" => f_fav = true,
                "isplayed" => f_played = true,
                "isunplayed" => f_unplayed = true,
                "isresumable" => f_resumable = true,
                _ => {}
            }
        }
    }
    let needs_watch_filter = is_played.is_some()
        || is_favorite.is_some()
        || f_fav
        || f_played
        || f_unplayed
        || f_resumable;
    let sortby = r.get("sortby");
    let needs_date_played_sort = !sortby.is_empty()
        && sortby
            .split(',')
            .any(|f| f.eq_ignore_ascii_case("dateplayed"));
    // Clone user.watch only when filtering or sorting by watch state; otherwise
    // look up only the keys of the final returned page slice.
    let watch_snapshot: Option<Map<String, V>> = if needs_watch_filter || needs_date_played_sort {
        Some(a.db.lock().unwrap().users.get(uid).ok_or(NO)?.watch.clone())
    } else {
        None
    };
    let watched = |k: &str| {
        watch_snapshot
            .as_ref()
            .and_then(|w| w.get(k))
            .unwrap_or(&unwatched)
    };
    let include_chapters = !r.get("enablechapters").eq_ignore_ascii_case("false");
    let page_out = |slice: &[&Item], total: usize, start: usize| -> Result {
        ok_json(&PageOut {
            items: render_items(a, uid, watch_snapshot.as_ref(), slice, include_chapters)?,
            total,
            start,
        })
    };
    // Materialize full Value copies only when the caller needs to mutate fields (Search/Hints).
    let materialize = |slice: &[&Item]| -> Result<Vec<V>> {
        if slice.is_empty() {
            return Ok(vec![]);
        }
        if let Some(ref w) = watch_snapshot {
            return Ok(slice
                .iter()
                .map(|i| {
                    let mut x = i.data.clone();
                    x["UserData"] = user_data(&i.key, w.get(&i.key).unwrap_or(&unwatched));
                    x
                })
                .collect());
        }
        let states: Vec<Option<V>> = {
            let db = a.db.lock().unwrap();
            let w = &db.users.get(uid).ok_or(NO)?.watch;
            slice.iter().map(|i| w.get(&i.key).cloned()).collect()
        };
        Ok(slice
            .iter()
            .zip(states)
            .map(|(i, state)| {
                let mut x = i.data.clone();
                x["UserData"] = user_data(&i.key, state.as_ref().unwrap_or(&unwatched));
                x
            })
            .collect())
    };
    let named = |v: &V, set: &std::collections::HashSet<String>| {
        v.as_str().is_some_and(|s| {
            if s.is_ascii() && set.len() <= 8 {
                set.iter().any(|w| w.eq_ignore_ascii_case(s))
            } else {
                set.contains(&s.to_lowercase())
            }
        })
    };
    // Latest checks types itself, as it may group episodes under their series.
    let typed = |i: &Item| latest || types_list.is_empty() || types_list.contains(&i.kind());
    // Query filters shared by every listing.
    let keep = |i: &Item| {
        let x = &i.data;
        let name = i.search.name();
        if (!starts.is_empty() && !name.starts_with(&starts))
            || (!below.is_empty() && name >= below.as_str())
        {
            return false;
        }
        if !ids_list.is_empty() && !ids_list.contains(&i.key.as_str()) {
            return false;
        }
        if !genre_ids.is_empty()
            && !genre_ids.iter().any(|id| {
                x["GenreItems"]
                    .as_array()
                    .is_some_and(|gs| gs.iter().any(|g| g["Id"] == *id))
            })
        {
            return false;
        }
        if want_ratings
            .as_ref()
            .is_some_and(|set| !named(&x["OfficialRating"], set))
            || want_genres.as_ref().is_some_and(|set| {
                !x["Genres"]
                    .as_array()
                    .is_some_and(|gs| gs.iter().any(|g| named(g, set)))
            })
            || want_years.as_ref().is_some_and(|ys| {
                !x["ProductionYear"]
                    .as_u64()
                    .is_some_and(|y| ys.contains(&y))
            })
        {
            return false;
        }
        if after.is_some() || before.is_some() {
            // PremiereDate is set whenever a year is known.
            let Some(date) = x["PremiereDate"].as_str().and_then(|d| d.get(..10)) else {
                return false;
            };
            let fits = |b: &Option<Option<String>>, f: fn(&str, &str) -> bool| {
                b.as_ref()
                    .is_none_or(|b| b.as_deref().is_some_and(|b| f(date, b)))
            };
            if !fits(&after, |d, b| d >= b) || !fits(&before, |d, b| d <= b) {
                return false;
            }
        }
        if !series_id.is_empty() && x["SeriesId"] != series_id {
            return false;
        }
        if !season_id.is_empty() && x["SeasonId"] != season_id {
            return false;
        }
        if !item_id.is_empty() && i.key != item_id {
            return false;
        }
        if !media_types.is_empty()
            && !media_types.iter().any(|m| {
                x["MediaType"]
                    .as_str()
                    .is_some_and(|t| t.eq_ignore_ascii_case(m))
            })
        {
            return false;
        }
        if needs_watch_filter {
            let ud = watched(&i.key);
            if let Some(want) = is_played
                && ud["Played"] != want
            {
                return false;
            }
            if let Some(want) = is_favorite
                && ud["IsFavorite"] != want
            {
                return false;
            }
            if f_fav && ud["IsFavorite"] != true {
                return false;
            }
            if f_played && ud["Played"] != true {
                return false;
            }
            if f_unplayed && ud["Played"] == true {
                return false;
            }
            if f_resumable && ud["PlaybackPositionTicks"].as_u64().unwrap_or(0) == 0 {
                return false;
            }
        }
        (parent.is_empty()
            || x["ParentId"] == parent
            || (deep && (x["LibraryId"] == parent || x["SeriesId"] == parent)))
            && typed(i)
    };
    let matches_query = |i: &Item| {
        query
            .as_ref()
            .is_none_or(|q| search::score(&i.search, q).is_some())
    };

    // Fast path for Shows/NextUp: operate purely on &Item references, cloning
    // and attaching UserData only for the final returned page slice.
    if p == ["Shows", "NextUp"] {
        let scan_watch = |w: &Map<String, V>| {
            let mut st = std::collections::HashSet::<&str>::new();
            let mut pi = Map::<usize, Option<String>>::new();
            for (k, s) in w {
                if let Some(idx) = all.at(k) {
                    if let Some(sid) = all[idx].data["SeriesId"].as_str() {
                        st.insert(sid);
                    }
                    if s["Played"] == true {
                        pi.insert(idx, s["LastPlayedDate"].as_str().map(str::to_owned));
                    }
                }
            }
            (st, pi)
        };
        let (started, played_info) = if let Some(ref w) = watch_snapshot {
            scan_watch(w)
        } else {
            let db = a.db.lock().unwrap();
            let w = &db.users.get(uid).ok_or(NO)?.watch;
            scan_watch(w)
        };
        let mut next: Vec<(&str, &Item)> = Vec::with_capacity(all.episodes.len());
        let mut buf: Vec<(usize, &Item)> = Vec::new();
        for (series, ep_indices) in &all.episodes {
            if !series_id.is_empty() && series != series_id {
                continue;
            }
            if started.contains(series.as_str()) {
                buf.clear();
                for &idx in ep_indices {
                    let e = &all[idx];
                    if allowed(e) && keep(e) && matches_query(e) {
                        buf.push((idx, e));
                    }
                }
                if buf.is_empty() {
                    continue;
                }
                buf.sort_by_key(|(_, e)| {
                    (
                        e.data["ParentIndexNumber"].as_u64(),
                        e.data["IndexNumber"].as_u64(),
                    )
                });
                let last = buf
                    .iter()
                    .enumerate()
                    .filter_map(|(pos, (idx, _))| played_info.get(idx).map(|d| (pos, d.as_deref())))
                    .max_by_key(|(_, d)| *d);
                let (start_idx, date) = match last {
                    Some((pos, d)) => (pos + 1, d.unwrap_or("")),
                    None => (0, ""),
                };
                if let Some(&(_, e)) = buf[start_idx..]
                    .iter()
                    .find(|(idx, _)| !played_info.contains_key(idx))
                {
                    next.push((date, e));
                }
            } else if let Some(e) = ep_indices
                .iter()
                .map(|&idx| &all[idx])
                .filter(|e| allowed(e) && keep(e))
                .min_by_key(|e| {
                    (
                        e.data["ParentIndexNumber"].as_u64(),
                        e.data["IndexNumber"].as_u64(),
                    )
                })
                .filter(|e| matches_query(e))
            {
                next.push(("", e));
            }
        }
        let total = next.len();
        let start = r.num("startindex").unwrap_or(0);
        let limit = r.num("limit").unwrap_or(total);
        if limit == 0 || start >= total {
            return ok(json!({"Items": [], "TotalRecordCount": total, "StartIndex": start}));
        }
        next.sort_by(|a, b| {
            b.0.cmp(a.0)
                .then_with(|| a.1.data["Name"].as_str().cmp(&b.1.data["Name"].as_str()))
        });
        let end = start.saturating_add(limit).min(total);
        let page_refs: Vec<&Item> = next[start..end].iter().map(|(_, e)| *e).collect();
        return page_out(&page_refs, total, start);
    }

    // Fast path for Movies/Recommendations: only inspect movies and similar movies.
    if p == ["Movies", "Recommendations"] {
        let limit = r.num("itemlimit").unwrap_or(8).clamp(1, 20);
        let (baseline, played_movies): (Option<&Item>, std::collections::HashSet<usize>) = {
            let scan_movies = |w: &Map<String, V>| {
                let mut best: Option<(&str, &Item)> = None;
                let mut played = std::collections::HashSet::new();
                for (k, s) in w {
                    if let Some(idx) = all.at(k) {
                        let it = &all[idx];
                        if it.kind() == "Movie" {
                            if s["Played"] == true {
                                played.insert(idx);
                            }
                            if allowed(it)
                                && let Some(date) = s["LastPlayedDate"].as_str()
                                && best.is_none_or(|(d, _)| date >= d)
                            {
                                best = Some((date, it));
                            }
                        }
                    }
                }
                (best.map(|(_, it)| it), played)
            };
            if let Some(ref w) = watch_snapshot {
                scan_movies(w)
            } else {
                let db = a.db.lock().unwrap();
                scan_movies(&db.users.get(uid).ok_or(NO)?.watch)
            }
        };
        let picks: Vec<&Item> = match baseline {
            Some(b) => all
                .similar(&b.key)
                .filter(|i| i.key != b.key)
                .filter(|i| {
                    i.kind() == "Movie"
                        && allowed(i)
                        && all
                            .at(&i.key)
                            .is_none_or(|idx| !played_movies.contains(&idx))
                        && keep(i)
                        && matches_query(i)
                })
                .take(limit)
                .collect(),
            None => {
                let mut movies: Vec<&Item> = all
                    .of_kind("Movie")
                    .iter()
                    .filter(|idx| !played_movies.contains(idx))
                    .map(|&idx| &all[idx])
                    .filter(|i| allowed(i) && keep(i))
                    .collect();
                if let Some(ref q) = query {
                    let mut ranked: Vec<_> = movies
                        .into_iter()
                        .filter_map(|i| Some((search::score(&i.search, q)?, i)))
                        .collect();
                    ranked.sort_by_key(|(score, i)| (std::cmp::Reverse(*score), i.search.rank()));
                    movies = ranked.into_iter().map(|(_, i)| i).collect();
                }
                movies.into_iter().take(limit).collect()
            }
        };
        if picks.is_empty() {
            return ok(json!([]));
        }
        let (name, id) = baseline.map_or(("", ""), |b| {
            (b.data["Name"].as_str().unwrap_or(""), b.key.as_str())
        });
        return ok(json!([{
            "BaselineItemName": name,
            "CategoryId": &hash(&format!("SimilarToRecentlyPlayed/{id}"))[..32],
            "RecommendationType": "SimilarToRecentlyPlayed",
            "Items": materialize(&picks)?
        }]));
    }

    // Fast path for Items/Counts when no query/filters narrow the catalog.
    if p == ["Items", "Counts"]
        && query.is_none()
        && starts.is_empty()
        && below.is_empty()
        && ids_list.is_empty()
        && genre_ids.is_empty()
        && want_ratings.is_none()
        && want_genres.is_none()
        && want_years.is_none()
        && after.is_none()
        && before.is_none()
        && series_id.is_empty()
        && season_id.is_empty()
        && item_id.is_empty()
        && media_types.is_empty()
        && types_list.is_empty()
        && parent.is_empty()
        && !needs_watch_filter
    {
        let count_kind = |kind: &str| {
            let idxs = all.of_kind(kind);
            if cap.is_none() {
                idxs.len()
            } else {
                idxs.iter().filter(|&&idx| allowed(&all[idx])).count()
            }
        };
        let (movies, series, episodes) = (
            count_kind("Movie"),
            count_kind("Series"),
            count_kind("Episode"),
        );
        return ok(json!({
            "MovieCount":movies,"SeriesCount":series,"EpisodeCount":episodes,
            "TrailerCount":0,"SongCount":0,"AlbumCount":0,"MusicVideoCount":0,
            "BoxSetCount":0,"BookCount":0,"ArtistCount":0,"ProgramCount":0,
            "ItemCount":movies + series + episodes
        }));
    }

    // Narrow to the items a route can return before any per-item work.
    let pool: Vec<&Item> = match (target, p) {
        (Some(k), _) => all.at(k).map(|i| &all[i]).into_iter().collect(),
        (_, ["Views"] | ["UserViews"]) => all
            .of_kind("CollectionFolder")
            .iter()
            .map(|&i| &all[i])
            .collect(),
        (_, ["Shows", k, "Seasons"]) => all.of(&all.seasons, k),
        (_, ["Shows", k, "Episodes"]) => all.of(&all.episodes, k),
        (_, ["Items", k, "Similar"]) => {
            let limit = r.num("limit").unwrap_or(12).min(50);
            if query.is_some() {
                all.similar(k).filter(|i| allowed(i)).collect()
            } else {
                all.similar(k)
                    .filter(|i| allowed(i) && keep(i))
                    .take(limit + 1)
                    .collect()
            }
        }
        (_, ["Items" | "UserItems", "Resume"]) => {
            // Most recently played first, as Jellyfin does, so a title just watched leads Up Next.
            // RFC 3339 UTC stamps sort as text; library order breaks ties.
            let resumable = |w: &Map<String, V>| -> Vec<(String, usize)> {
                w.iter()
                    .filter(|(_, s)| s["PlaybackPositionTicks"].as_u64().unwrap_or(0) > 0)
                    .filter_map(|(k, s)| {
                        let played = s["LastPlayedDate"].as_str().unwrap_or_default();
                        all.at(k).map(|i| (played.to_owned(), i))
                    })
                    .collect()
            };
            let mut at = if let Some(ref w) = watch_snapshot {
                resumable(w)
            } else {
                let db = a.db.lock().unwrap();
                resumable(&db.users.get(uid).ok_or(NO)?.watch)
            };
            at.sort_unstable_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
            at.into_iter().map(|(_, i)| &all[i]).collect()
        }
        _ if !item_id.is_empty() => all.at(item_id).map(|i| &all[i]).into_iter().collect(),
        _ if !ids_list.is_empty() => {
            let mut at: Vec<usize> = ids_list.iter().filter_map(|id| all.at(id)).collect();
            at.sort_unstable();
            at.dedup();
            at.into_iter().map(|i| &all[i]).collect()
        }
        _ if !series_id.is_empty() => {
            let mut at: Vec<usize> = all
                .seasons
                .get(series_id)
                .into_iter()
                .flatten()
                .chain(all.episodes.get(series_id).into_iter().flatten())
                .copied()
                .collect();
            at.sort_unstable();
            at.into_iter().map(|i| &all[i]).collect()
        }
        _ if !types_list.is_empty() && !latest => {
            if types_list.len() == 1 {
                all.of_kind(types_list[0])
                    .iter()
                    .map(|&i| &all[i])
                    .collect()
            } else {
                let mut at: Vec<usize> = types_list
                    .iter()
                    .flat_map(|t| all.of_kind(t).iter().copied())
                    .collect();
                at.sort_unstable();
                at.dedup();
                at.into_iter().map(|i| &all[i]).collect()
            }
        }
        _ => all.iter().collect(),
    };
    let items = pool.into_iter().filter(|i| allowed(i)).collect::<Vec<_>>();
    // Parental filtering ran first. Rank only what the caller may see.
    let ranked = match &query {
        Some(q) => {
            let mut ranked = items
                .into_iter()
                .filter_map(|i| Some((search::score(&i.search, q)?, i)))
                .collect::<Vec<_>>();
            ranked.sort_by_key(|(score, i)| (std::cmp::Reverse(*score), i.search.rank()));
            ranked
        }
        None => items.into_iter().map(|i| (0, i)).collect(),
    };
    if p == ["Search", "Hints"] {
        // Copy only the returned page.
        let mut hits = ranked
            .into_iter()
            .filter(|(_, i)| keep(i))
            .map(|(score, i)| (score, i.search.rank(), Ok(i)))
            .collect::<Vec<_>>();
        let channels = channel_hits(a, live_access, query.as_ref(), r);
        if !channels.is_empty() {
            hits.extend(channels.into_iter().map(|(score, x)| (score, 1, Err(x))));
            hits.sort_by_key(|h| (std::cmp::Reverse(h.0), h.1));
        }
        let total = hits.len();
        let page_hits: Vec<_> = hits
            .into_iter()
            .skip(r.num("startindex").unwrap_or(0))
            .take(r.num("limit").unwrap_or(24).min(100))
            .collect();
        let item_refs: Vec<&Item> = page_hits
            .iter()
            .filter_map(|(_, _, hit)| hit.as_ref().ok().copied())
            .collect();
        let mut materialized = materialize(&item_refs)?.into_iter();
        let hints = page_hits
            .into_iter()
            .map(|(_, _, hit)| {
                let mut x = match hit {
                    Ok(_) => materialized.next().unwrap(),
                    Err(channel) => channel,
                };
                x["ItemId"] = x["Id"].clone();
                x
            })
            .collect::<Vec<_>>();
        return ok(json!({"SearchHints":hints,"TotalRecordCount":total}));
    }
    let items = ranked.into_iter().map(|(_, i)| i).collect::<Vec<_>>();
    if latest {
        // Group under the series only within a library, as Jellyfin home rows ask.
        // Unscoped Latest keeps episodes.
        let group = !parent.is_empty() && !r.get("groupitems").eq_ignore_ascii_case("false");
        let typed = |kind: &str| {
            types_list.is_empty()
                || types_list
                    .iter()
                    .any(|&t| t == kind || (group && kind == "Episode" && t == "Series"))
        };
        let mut leaves = items
            .into_iter()
            .filter(|i| i.data["IsFolder"] == false && typed(i.kind()) && keep(i))
            .collect::<Vec<_>>();
        // Newest first. Items with the same mtime come in reverse catalog order.
        leaves.sort_by_key(|i| i.modified);
        let limit = r.num("limit").unwrap_or(20).min(100);
        let mut seen = std::collections::HashSet::new();
        let mut chosen = Vec::with_capacity(limit.min(leaves.len()));
        for leaf in leaves.into_iter().rev() {
            if chosen.len() >= limit {
                break;
            }
            let series = (group && leaf.kind() == "Episode")
                .then(|| all.at(leaf.data["SeriesId"].as_str()?))
                .flatten()
                .map(|n| &all[n])
                .filter(|s| allowed(s));
            let shown = series.unwrap_or(leaf);
            if seen.insert(&shown.key) {
                chosen.push(shown);
            }
        }
        return ok_json(&render_items(
            a,
            uid,
            watch_snapshot.as_ref(),
            &chosen,
            include_chapters,
        )?);
    }
    // Jellyfin name items. A genre ID matches its GenreItems ID.
    let name_entry = |name: &str, kind: &str| {
        let key = match kind {
            "Genre" => name.to_owned(),
            _ => format!("{kind}/{name}"),
        };
        json!({"Name": name, "Id": &hash(&key)[..32], "Type": kind})
    };
    // Answer cheap routes without copying any item data.
    match p {
        ["Genres"] => {
            let mut set = std::collections::HashSet::<&str>::new();
            for i in items.iter().filter(|i| keep(i)) {
                if let Some(gs) = i.data["Genres"].as_array() {
                    for g in gs.iter().filter_map(V::as_str) {
                        set.insert(g);
                    }
                }
            }
            let mut out: Vec<&str> = set.into_iter().collect();
            out.sort_unstable();
            return page(out.into_iter().map(|g| name_entry(g, "Genre")).collect(), r);
        }
        ["Years"] => {
            let mut set = std::collections::HashSet::<u64>::new();
            for i in items.iter().filter(|i| keep(i)) {
                if let Some(y) = i.data["ProductionYear"].as_u64() {
                    set.insert(y);
                }
            }
            let mut out: Vec<u64> = set.into_iter().collect();
            out.sort_unstable_by(|a, b| b.cmp(a));
            return page(
                out.into_iter()
                    .map(|y| name_entry(&y.to_string(), "Year"))
                    .collect(),
                r,
            );
        }
        ["Items", f @ ("Filters" | "Filters2")] => {
            // Single pass over matching items collecting genres, years and ratings.
            let mut genre_set = std::collections::HashSet::<&str>::new();
            let mut year_set = std::collections::HashSet::<u64>::new();
            let mut rating_set = std::collections::HashSet::<&str>::new();
            for i in items.iter().filter(|i| keep(i)) {
                if let Some(gs) = i.data["Genres"].as_array() {
                    for g in gs.iter().filter_map(V::as_str) {
                        genre_set.insert(g);
                    }
                }
                if let Some(y) = i.data["ProductionYear"].as_u64() {
                    year_set.insert(y);
                }
                if let Some(rating) = i.data["OfficialRating"].as_str().filter(|s| !s.is_empty()) {
                    rating_set.insert(rating);
                }
            }
            let mut genres: Vec<&str> = genre_set.into_iter().collect();
            genres.sort_unstable();
            let mut years: Vec<u64> = year_set.into_iter().collect();
            years.sort_unstable_by(|a, b| b.cmp(a));
            let mut ratings: Vec<&str> = rating_set.into_iter().collect();
            ratings.sort_unstable();
            let genres_json = match *f {
                "Filters" => json!(genres),
                _ => json!(
                    genres
                        .into_iter()
                        .map(|g| name_entry(g, "Genre"))
                        .collect::<Vec<_>>()
                ),
            };
            return ok(
                json!({"Genres":genres_json,"Tags":[],"Years":years,"OfficialRatings":ratings}),
            );
        }
        ["Views"] | ["UserViews"] => {
            let views: Vec<&Item> = items
                .into_iter()
                .filter(|i| i.kind() == "CollectionFolder" && keep(i))
                .collect();
            let total = views.len();
            let start = r.num("startindex").unwrap_or(0);
            let limit = r.num("limit").unwrap_or(total);
            let end = start.saturating_add(limit).min(total);
            let slice = if start < end { &views[start..end] } else { &[] };
            return page_out(slice, total, start);
        }
        ["Items", "Counts"] => {
            let mut n = Map::<&str, usize>::new();
            for i in items.iter().filter(|i| keep(i)) {
                *n.entry(i.kind()).or_default() += 1
            }
            let count = |k: &str| n.get(k).copied().unwrap_or(0);
            let (movies, series, episodes) = (count("Movie"), count("Series"), count("Episode"));
            return ok(json!({
                "MovieCount":movies,"SeriesCount":series,"EpisodeCount":episodes,
                "TrailerCount":0,"SongCount":0,"AlbumCount":0,"MusicVideoCount":0,
                "BoxSetCount":0,"BookCount":0,"ArtistCount":0,"ProgramCount":0,
                "ItemCount":movies + series + episodes
            }));
        }
        _ => {}
    }

    // Filter, sort, and slice purely on &Item references; clone and attach
    // UserData ONLY for the final returned page slice.
    let mut list: Vec<&Item> = match p {
        ["Items"] => items
            .into_iter()
            .filter(|i| i.kind() != "CollectionFolder" && keep(i))
            .collect(),
        ["Items" | "UserItems", "Resume"] => items.into_iter().filter(|i| keep(i)).collect(),
        ["Shows", k, ty] => {
            let kind = ty.trim_end_matches('s');
            items
                .into_iter()
                .filter(|i| i.kind() == kind && i.data["SeriesId"] == *k && keep(i))
                .collect()
        }
        ["Items", k, "Similar"] => {
            let limit = r.num("limit").unwrap_or(12).min(50);
            let mut matched: Vec<&Item> = items
                .into_iter()
                .filter(|i| keep(i))
                .take(limit + 1)
                .collect();
            let ty = matched.iter().find(|i| i.key == *k).ok_or(MISS)?.kind();
            matched.retain(|i| i.kind() == ty && i.key != *k);
            matched.truncate(limit);
            matched
        }
        ["Items", k] => {
            let found = items
                .into_iter()
                .find(|i| i.key == *k && keep(i))
                .ok_or(MISS)?;
            return ok_json(&render_items(a, uid, watch_snapshot.as_ref(), &[found], true)?[0]);
        }
        _ => return Err(MISS),
    };

    let total = list.len();
    let start = r.num("startindex").unwrap_or(0);
    let limit = r.num("limit").unwrap_or(total);
    if limit == 0 || start >= total {
        return ok(json!({"Items": [], "TotalRecordCount": total, "StartIndex": start}));
    }
    let end = start.saturating_add(limit).min(total);
    if !sortby.is_empty() {
        let asc = r.get("sortorder").eq_ignore_ascii_case("ascending");
        let desc = r.get("sortorder").eq_ignore_ascii_case("descending");
        let fields: Vec<String> = sortby
            .rsplit(',')
            .filter(|f| !f.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        let last_pass = fields.len().saturating_sub(1);
        for (pass, field) in fields.iter().enumerate() {
            if field == "random" {
                let seed = r.get("seed");
                if !seed.is_empty() {
                    let base = fnv1a_bytes(fnv1a_bytes(FNV_OFFSET, seed.as_bytes()), b"|");
                    let mut keyed: Vec<(u64, &str, &Item)> = list
                        .iter()
                        .map(|&item| {
                            let id = item.data["Id"].as_str().unwrap_or(&item.key);
                            (splitmix64_step(fnv1a_bytes(base, id.as_bytes())), id, item)
                        })
                        .collect();
                    let cmp = |a: &(u64, &str, &Item), b: &(u64, &str, &Item)| {
                        a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1))
                    };
                    if pass == last_pass && end < keyed.len() / 2 {
                        keyed.select_nth_unstable_by(end, cmp);
                        keyed.truncate(end);
                        keyed.sort_unstable_by(cmp);
                        let page_refs: Vec<&Item> = keyed[start..end].iter().map(|e| e.2).collect();
                        return page_out(&page_refs, total, start);
                    }
                    keyed.sort_unstable_by(cmp);
                    list.clear();
                    list.extend(keyed.into_iter().map(|e| e.2));
                } else {
                    use rand::seq::SliceRandom;
                    list.shuffle(&mut rand::thread_rng());
                }
                continue;
            }
            // Newest first unless asked otherwise, for Recently Added.
            let descending = if field == "datecreated" { !asc } else { desc };
            // Extract each item's sort key once (O(N) lookups instead of O(N log N)),
            // keeping the prior position for exact stable tie-breaking.
            let mut keyed: Vec<(usize, Option<&V>, &Item)> = list
                .iter()
                .enumerate()
                .map(|(idx, &item)| {
                    let key = match field.as_str() {
                        "sortname" | "name" => item.data.get("Name"),
                        "datecreated" => item.data.get("DateCreated"),
                        "dateplayed" => watched(&item.key).get("LastPlayedDate"),
                        "productionyear" => item.data.get("ProductionYear"),
                        "premieredate" => item.data.get("PremiereDate"),
                        "indexnumber" => item.data.get("IndexNumber"),
                        "parentindexnumber" => item.data.get("ParentIndexNumber"),
                        "runtimeticks" => item.data.get("RunTimeTicks"),
                        _ => prop(&item.data, field),
                    };
                    (idx, key, item)
                })
                .collect();
            let cmp = |a: &(usize, Option<&V>, &Item), b: &(usize, Option<&V>, &Item)| {
                let ord = cmp_value(a.1, b.1);
                let ord = if descending { ord.reverse() } else { ord };
                ord.then_with(|| a.0.cmp(&b.0))
            };
            // On the final pass, partition only the prefix needed for [start..end].
            if pass == last_pass && end < keyed.len() / 2 {
                keyed.select_nth_unstable_by(end, cmp);
                keyed.truncate(end);
                keyed.sort_unstable_by(cmp);
                let page_refs: Vec<&Item> = keyed[start..end].iter().map(|e| e.2).collect();
                return page_out(&page_refs, total, start);
            }
            keyed.sort_unstable_by(cmp);
            list.clear();
            list.extend(keyed.into_iter().map(|e| e.2));
        }
    }
    page_out(&list[start..end], total, start)
}

// Stable 64-bit rank: FNV-1a 64 over UTF-8 bytes, then one SplitMix64 step.
// Matches client HomeComposer/compose.js rank bit-for-bit for seeded Random lists.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
fn fnv1a_bytes(mut state: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        state = (state ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    state
}
fn splitmix64_step(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
#[cfg(test)]
pub(crate) fn rank(key: &str) -> u64 {
    splitmix64_step(fnv1a_bytes(FNV_OFFSET, key.as_bytes()))
}

// Live TV channels that match a search, only for users allowed Live TV.
#[cfg(feature = "live-tv")]
fn channel_hits(
    a: &App,
    live_access: bool,
    query: Option<&search::Query>,
    r: &Call,
) -> Vec<(u32, V)> {
    let types = r.get("includeitemtypes");
    match query {
        Some(q)
            if a.live_enabled()
                && live_access
                && (types.is_empty() || types.split(',').any(|t| t == "TvChannel")) =>
        {
            a.live.search(q)
        }
        _ => vec![],
    }
}
#[cfg(not(feature = "live-tv"))]
fn channel_hits(_: &App, _: bool, _: Option<&search::Query>, _: &Call) -> Vec<(u32, V)> {
    vec![]
}
#[cfg(test)]
impl Item {
    pub(crate) fn data_mut(&mut self) -> &mut V {
        &mut self.data
    }
}
#[cfg(test)]
impl Subs {
    pub(crate) fn free(&self) -> usize {
        self.jobs.available_permits()
    }
}
#[cfg(test)]
impl Art {
    pub(crate) fn free(&self) -> usize {
        self.jobs.available_permits()
    }
    // As after a restart: the memory cache starts empty.
    pub(crate) fn forget(&self) {
        *self.cache.lock().unwrap() = Default::default();
    }
    pub(crate) fn disk(&self) -> &Thumbs {
        self.disk.as_ref().unwrap()
    }
    pub(crate) async fn serve_for_bench(
        &self,
        file: fs::File,
        path: &Path,
        w: Option<usize>,
        h: Option<usize>,
        fmt: &str,
    ) -> Result {
        self.serve(file, path, w, h, fmt).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_state_keeps_artwork_in_the_working_directory() {
        assert_eq!(art_dir(Path::new("state.json")), Path::new("./artwork"));
        let art = canonical(&art_dir(Path::new("state.json"))).unwrap();
        assert!(art.is_absolute() && art.ends_with("artwork"));
        // An empty root never matches a path.
        assert!(open(Path::new(""), Path::new("/etc/hosts")).is_err());
    }
    #[test]
    fn release_names_give_clean_titles_and_episode_numbers() {
        for (stem, title) in [
            (
                "The.Movie.2020.1080p.BluRay.x264-GROUP",
                ("The Movie", Some(2020)),
            ),
            (
                "Show_S01E02_Title_2160p_WEBDL_HEVC",
                ("Show S01E02 Title", None),
            ),
            ("Some Movie (1999) 720p", ("Some Movie", Some(1999))),
            ("Mr. Smith Goes (1939)", ("Mr. Smith Goes", Some(1939))),
            (
                "Little Fockers (2010) Bluray-1080p",
                ("Little Fockers", Some(2010)),
            ),
            ("Spider-Man (2002) WEBDL-2160p", ("Spider-Man", Some(2002))),
            (
                "The Lego Movie (2014) Remux-1080p Proper",
                ("The Lego Movie", Some(2014)),
            ),
            ("Blade Runner 2049", ("Blade Runner 2049", None)),
            (
                "Blade Runner 2049 (2017) Bluray-2160p",
                ("Blade Runner 2049", Some(2017)),
            ),
            (
                "2001 A Space Odyssey (1968)",
                ("2001 A Space Odyssey", Some(1968)),
            ),
            ("1917", ("1917", None)),
            ("(2010)", ("(2010)", None)),
            ("Film", ("Film", None)),
            ("1080p", ("1080p", None)),
        ] {
            let (want, year) = title;
            assert_eq!(clean_title(stem), (want.to_owned(), year), "{stem}");
        }
        for (stem, numbers) in [
            ("Show.S01E02.Title", Some((1, 2))),
            ("show s10e100 x265", Some((10, 100))),
            ("Show - 1x02 - Title", Some((1, 2))),
            ("Show 2x13", Some((2, 13))),
            ("Movie.1920x1080", None),
            ("Seasons", None),
            ("Ss01e", None),
            ("x", None),
        ] {
            assert_eq!(episode_numbers(stem), numbers, "{stem}");
        }
    }
    #[test]
    fn multi_episode_nfo_keeps_the_first_episode_and_the_strictest_rating() {
        let episode = |n: u32, title: &str, mpaa: &str| {
            format!(
                "<episodedetails>\n  <title>{title}</title>\n  <season>13</season>\n  \
                 <episode>{n}</episode>\n  <aired>2022-11-1{n}</aired>\n  \
                 <plot>Plot {n}.</plot>\n  <mpaa>{mpaa}</mpaa>\n  <genre>Animation</genre>\n  \
                 <fileinfo><streamdetails><video><codec>h264</codec><width>1920</width>\
                 <height>1080</height></video></streamdetails></fileinfo>\n</episodedetails>"
            )
        };
        let decl = "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n";
        let field = |nfo: &Nfo, tag: &str| nfo.fields.get(tag).cloned().unwrap_or_default();
        // Sonarr writes a declaration before each document, or only before the first.
        for xml in [
            format!(
                "\u{feff}{decl}{}\n{decl}{}\n",
                episode(1, "First Half", "TV-Y7"),
                episode(2, "Second Half", "TV-Y7")
            ),
            format!(
                "{decl}{}\n{}",
                episode(1, "First Half", "TV-Y7"),
                episode(2, "Second Half", "TV-Y7")
            ),
        ] {
            let nfo = parse_nfo(&xml, 0, (0, 0));
            assert_eq!(field(&nfo, "title"), "First Half / Second Half");
            assert_eq!(field(&nfo, "season"), "13");
            assert_eq!(field(&nfo, "episode"), "1");
            assert_eq!(field(&nfo, "aired"), "2022-11-11");
            assert_eq!(field(&nfo, "plot"), "Plot 1.");
            assert_eq!(field(&nfo, "mpaa"), "TV-Y7");
            assert_eq!(nfo.genres, ["Animation"]);
            assert_eq!(nfo.streams.len(), 1);
        }
        // The strictest rating wins. An unknown or empty label is unrated, the strictest.
        for (first, second, want) in [
            ("TV-PG", "TV-14", "TV-14"),
            ("TV-14", "TV-PG", "TV-14"),
            ("TV-PG", "TV-PG-V", "TV-PG"),
            ("TV-G", "", ""),
            ("Not Rated", "TV-MA", "Not Rated"),
        ] {
            let xml = format!(
                "{decl}{}{decl}{}",
                episode(1, "A", first),
                episode(2, "B", second)
            );
            let nfo = parse_nfo(&xml, 0, (0, 0));
            assert_eq!(field(&nfo, "mpaa"), want, "{first} {second}");
        }
        let scores = "<episodedetails><ratingscore>7</ratingscore></episodedetails>\
                      <episodedetails><ratingscore>14</ratingscore></episodedetails>";
        assert_eq!(field(&parse_nfo(scores, 0, (0, 0)), "ratingscore"), "14");
        // One document parses as before. Invalid XML yields no fields.
        let single = format!("{decl}{}", episode(1, "", "TV-G"));
        let nfo = parse_nfo(&single, 0, (0, 0));
        assert_eq!(field(&nfo, "title"), "");
        assert!(nfo.fields.contains_key("title"));
        assert_eq!(field(&nfo, "mpaa"), "TV-G");
        for invalid in [
            "not xml",
            "<episodedetails><title>A</title>",
            "<episodedetails/>trailing",
            "<episodedetails><title>A</title></episodedetails>text<episodedetails/>",
            "<?xml version=\"1.0\"?><!DOCTYPE x><episodedetails/><episodedetails/>",
        ] {
            assert!(parse_nfo(invalid, 0, (0, 0)).fields.is_empty(), "{invalid}");
        }
    }
    #[test]
    fn art_cache_caps_entries_and_bytes() {
        let mut cache = ArtCache::default();
        for n in 0..ART_ENTRIES + 52 {
            cache.put(n.to_string(), "image/png", Bytes::from_static(b"x"));
        }
        assert_eq!(cache.entries.len(), ART_ENTRIES);
        assert!(cache.get("0").is_none() && cache.get(&ART_ENTRIES.to_string()).is_some());
        for n in 0..40 {
            cache.put(
                format!("big{n}"),
                "image/png",
                Bytes::from(vec![0; 1 << 20]),
            );
        }
        assert!(cache.bytes <= ART_CACHE);
        assert_eq!(
            cache.bytes,
            cache.entries.values().map(|e| e.2.len()).sum::<usize>()
        );
    }
}
