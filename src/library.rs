use super::*;
pub(crate) mod genres;
mod inventory;
mod request_file;
use chrono::Datelike;
use std::path::Path;
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    CollectionFolder,
    Movie,
    Series,
    Season,
    Episode,
}
impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::CollectionFolder => "CollectionFolder",
            Self::Movie => "Movie",
            Self::Series => "Series",
            Self::Season => "Season",
            Self::Episode => "Episode",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "CollectionFolder" => Some(Self::CollectionFolder),
            "Movie" => Some(Self::Movie),
            "Series" => Some(Self::Series),
            "Season" => Some(Self::Season),
            "Episode" => Some(Self::Episode),
            _ => None,
        }
    }
    fn is_folder(self) -> bool {
        matches!(self, Self::CollectionFolder | Self::Series | Self::Season)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CollectionType {
    Movies,
    TvShows,
}
impl CollectionType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Movies => "movies",
            Self::TvShows => "tvshows",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageKind {
    Primary,
    Backdrop,
    Logo,
    Thumb,
}
impl ImageKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Backdrop => "Backdrop",
            Self::Logo => "Logo",
            Self::Thumb => "Thumb",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "Primary" => Some(Self::Primary),
            "Backdrop" => Some(Self::Backdrop),
            "Logo" => Some(Self::Logo),
            "Thumb" => Some(Self::Thumb),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind {
    Video,
    Audio,
    Complex,
    Logo,
    Subtitle,
    Buttons,
    Control,
    Metadata,
    Unknown,
}
impl StreamKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Complex => "Complex",
            Self::Logo => "Logo",
            Self::Subtitle => "Subtitle",
            Self::Buttons => "Buttons",
            Self::Control => "Control",
            Self::Metadata => "Metadata",
            Self::Unknown => "Unknown",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "Video" => Some(Self::Video),
            "Audio" => Some(Self::Audio),
            "Complex" => Some(Self::Complex),
            "Logo" => Some(Self::Logo),
            "Subtitle" => Some(Self::Subtitle),
            "Buttons" => Some(Self::Buttons),
            "Control" => Some(Self::Control),
            "Metadata" => Some(Self::Metadata),
            "Unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamExtra {
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_commentary: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_forced: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_external: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_text_subtitle: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    codec_tag: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_range: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_range_type: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dv_profile: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dv_compat: Option<u8>,
}
impl StreamExtra {
    fn is_empty(&self) -> bool {
        self.language.is_none()
            && self.title.is_none()
            && self.is_commentary.is_none()
            && self.is_default.is_none()
            && self.is_forced.is_none()
            && self.is_external.is_none()
            && self.is_text_subtitle.is_none()
            && self.codec_tag.is_none()
            && self.video_range.is_none()
            && self.video_range_type.is_none()
            && self.dv_profile.is_none()
            && self.dv_compat.is_none()
    }
}
type SharedStr = Arc<str>;
fn empty_str() -> SharedStr {
    static EMPTY: std::sync::OnceLock<SharedStr> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Arc::from("")).clone()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct MediaStream {
    pub kind: StreamKind,
    pub codec: SharedStr,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Box<StreamExtra>>,
}
impl MediaStream {
    fn from_value(v: &V) -> Option<Self> {
        let kind = StreamKind::parse(v["Type"].as_str()?)?;
        let codec = SharedStr::from(v["Codec"].as_str().unwrap_or(""));
        let u32_of = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok());
        let u8_of = |k: &str| v[k].as_u64().and_then(|n| u8::try_from(n).ok());
        let str_of = |k: &str| v[k].as_str().map(Box::<str>::from);
        let extra = StreamExtra {
            language: str_of("Language"),
            title: str_of("Title"),
            is_commentary: v["IsCommentary"].as_bool(),
            is_default: v["IsDefault"].as_bool(),
            is_forced: v["IsForced"].as_bool(),
            is_external: v["IsExternal"].as_bool(),
            is_text_subtitle: v["IsTextSubtitleStream"].as_bool(),
            codec_tag: str_of("CodecTag"),
            video_range: str_of("VideoRange"),
            video_range_type: str_of("VideoRangeType"),
            dv_profile: u8_of("DvProfile"),
            dv_compat: u8_of("DvBlSignalCompatibilityId"),
        };
        Some(Self {
            kind,
            codec,
            width: u32_of("Width"),
            height: u32_of("Height"),
            channels: u32_of("Channels"),
            extra: (!extra.is_empty()).then(|| Box::new(extra)),
        })
    }
    fn is_embedded_text_subtitle(&self) -> bool {
        self.extra
            .as_deref()
            .is_some_and(|e| e.is_external == Some(false) && e.is_text_subtitle == Some(true))
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Chapter {
    #[serde(rename = "StartPositionTicks")]
    pub start_ticks: u64,
    #[serde(rename = "Name")]
    pub name: Option<Box<str>>,
}
impl Chapter {
    fn from_value(v: &V) -> Option<Self> {
        Some(Self {
            start_ticks: v["StartPositionTicks"].as_u64()?,
            name: v["Name"].as_str().map(Box::<str>::from),
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    container: SharedStr,
    size: u64,
    bitrate: Option<u64>,
    runtime_ticks: u64,
    streams: Box<[MediaStream]>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    chapters: Box<[Chapter]>,
}
fn is_empty_slice<T>(s: &[T]) -> bool {
    s.is_empty()
}
fn server_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| hash("corrosion")[..32].to_owned())
}
fn is_empty_shared(s: &str) -> bool {
    s.is_empty()
}

type BlurHash = (ImageKind, Box<str>, Box<str>);

#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    root: PathBuf,
    pub key: String,
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collection: Option<CollectionType>,
    name: Box<str>,
    parent_id: Box<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library_id: Option<SharedStr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    series_id: Option<SharedStr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    series_name: Option<SharedStr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    season_id: Option<SharedStr>,
    #[serde(default, skip_serializing_if = "str::is_empty")]
    overview: Box<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    premiere: Option<chrono::NaiveDate>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    genres: Box<[SharedStr]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<SharedStr>,
    #[serde(skip)]
    original_genres: Option<Box<[SharedStr]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    genre_hint: Option<Box<str>>,
    #[serde(default = "empty_str", skip_serializing_if = "is_empty_shared")]
    official_rating: SharedStr,
    primary_aspect: f64,
    // True only when `primary_aspect` came from a measured header matching the current primary tag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    primary_aspect_measured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_index_number: Option<u32>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    image_tags: Box<[(ImageKind, Box<str>)]>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    blurhashes: Box<[BlurHash]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_backdrop: Option<Box<(SharedStr, SharedStr)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media: Option<Box<MediaInfo>>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    images: Box<[(ImageKind, PathBuf)]>,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    subs: Box<[(usize, PathBuf)]>,
    rating: Rating,
    modified: Option<std::time::SystemTime>,
    // Built by Catalog::new from the item's fields.
    #[serde(skip)]
    search: search::Entry,
    // Exact index in Catalog.items, assigned by Catalog::new so duplicate keys stay distinct.
    #[serde(skip)]
    slot: usize,
}
fn key(path: &Path) -> String {
    hash(&path.to_string_lossy())[..32].into()
}
// Path plus device, inode, size and mtime, keyed with the installation secret.
// Replacing a file changes its tag, so a tagged URL can be cached as immutable.
fn image_tag(file: &Path, tag_key: &str) -> String {
    use std::os::unix::fs::MetadataExt;
    let stamp = fs::symlink_metadata(file).ok().map(|m| {
        let mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos());
        (m.dev(), m.ino(), m.len(), mtime)
    });
    keyed_tag(tag_key, &format!("{}/{stamp:?}", file.to_string_lossy()))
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
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, ResolveFlags, openat2};
        if !p
            .components()
            .skip(1)
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err(MISS);
        }
        match openat2(
            CWD,
            p,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        ) {
            Ok(fd) => {
                let file: fs::File = fd.into();
                return if file.metadata().is_ok_and(|m| m.is_file()) {
                    Ok(file)
                } else {
                    Err(MISS)
                };
            }
            Err(
                rustix::io::Errno::NOSYS | rustix::io::Errno::PERM | rustix::io::Errno::NAMETOOLONG,
            ) => {}
            Err(_) => return Err(MISS),
        }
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
    streams: Box<[MediaStream]>,
    ticks: u64,
    #[serde(default, skip_serializing_if = "is_empty_slice")]
    chapters: Box<[Chapter]>,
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
    let (streams, ticks, chapters) = tracks.map_or_else(
        || (Box::default(), 0, Box::default()),
        |t| {
            let streams = t
                .streams
                .iter()
                .map(|v| {
                    MediaStream::from_value(v).unwrap_or(MediaStream {
                        kind: StreamKind::Unknown,
                        codec: empty_str(),
                        width: None,
                        height: None,
                        channels: None,
                        extra: None,
                    })
                })
                .collect();
            (
                streams,
                t.ticks,
                t.chapters.iter().filter_map(Chapter::from_value).collect(),
            )
        },
    );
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
    #[serde(
        rename = "inventory_source_v2",
        skip_serializing_if = "Option::is_none"
    )]
    source: Option<Box<request_file::Source>>,
    size: u64,
    mtime: (i64, i64),
    // First element of each name in NFO_TAGS, present even when empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mpaa: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ratingscore: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plot: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    year: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    premiered: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aired: Option<Box<str>>,
    #[serde(skip_serializing_if = "is_empty_slice")]
    genres: Box<[Box<str>]>,
    // Movie set (Kodi <set><name>, or legacy <set> text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<Box<str>>,
    // Video and audio stream details in document order.
    #[serde(skip_serializing_if = "is_empty_slice")]
    streams: Box<[MediaStream]>,
    // NFO_VERSION at parse time. An older entry is parsed again.
    version: u32,
}
impl Nfo {
    fn set_field(&mut self, tag: &str, value: Box<str>) {
        match tag {
            "title" => self.title = Some(value),
            "mpaa" => self.mpaa = Some(value),
            "ratingscore" => self.ratingscore = Some(value),
            "plot" => self.plot = Some(value),
            "year" => self.year = Some(value),
            "runtime" => self.runtime = Some(value),
            "episode" => self.episode = Some(value),
            "season" => self.season = Some(value),
            "premiered" => self.premiered = Some(value),
            "aired" => self.aired = Some(value),
            _ => {}
        }
    }
    #[cfg(test)]
    fn fields_empty(&self) -> bool {
        self.title.is_none()
            && self.mpaa.is_none()
            && self.ratingscore.is_none()
            && self.plot.is_none()
            && self.year.is_none()
            && self.runtime.is_none()
            && self.episode.is_none()
            && self.season.is_none()
            && self.premiered.is_none()
            && self.aired.is_none()
    }
}
pub type Nfos = Map<PathBuf, Nfo>;
// Bump when NFO_TAGS or parsing changes.
const NFO_VERSION: u32 = 4;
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
#[cfg(test)]
fn parse_nfo(xml: &str, size: u64, mtime: (i64, i64)) -> Nfo {
    parse_metadata(xml, size, mtime, false)
}

fn parse_metadata(xml: &str, size: u64, mtime: (i64, i64), inventory: bool) -> Nfo {
    let mut nfo = Nfo {
        size,
        mtime,
        version: NFO_VERSION,
        source: inventory.then(|| Box::new(request_file::Source::Unknown)),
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
    if let Some(source) = &mut nfo.source
        && size <= 512 * 1024
    {
        **source = if multiple {
            request_file::episodes(xml, roots.len()).unwrap_or(request_file::Source::Unknown)
        } else {
            request_file::scanned(first)
        };
    }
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
                .map(Box::<str>::from),
            "ratingscore" => found
                .max_by_key(|v| v.parse::<u32>().unwrap_or(0))
                .map(Box::<str>::from),
            // Join the episode titles with " / ", as Jellyfin does.
            "title" => {
                let titles: Vec<_> = found.collect();
                (!titles.is_empty()).then(|| {
                    let titles = titles.into_iter().rev().filter(|t| !t.is_empty());
                    titles.collect::<Vec<_>>().join(" / ").into_boxed_str()
                })
            }
            _ => find(first, tag).map(Box::<str>::from),
        };
        if let Some(text) = value {
            nfo.set_field(tag, text);
        }
    }
    nfo.genres = first
        .descendants()
        .filter(|n| n.has_tag_name("genre"))
        .filter_map(|n| n.text())
        .map(Box::<str>::from)
        .collect();
    nfo.set = first
        .children()
        .find(|n| n.has_tag_name("set"))
        .and_then(
            |set| match set.children().find(|n| n.has_tag_name("name")) {
                Some(name) => name.text(),
                None => set.text(),
            },
        )
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Box::<str>::from);
    let mut streams = vec![];
    for node in first
        .descendants()
        .filter(|n| n.has_tag_name("video") || n.has_tag_name("audio"))
    {
        let kind = if node.has_tag_name("video") {
            StreamKind::Video
        } else {
            StreamKind::Audio
        };
        let value = |name: &str| {
            node.children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
                .unwrap_or("")
        };
        streams.push(MediaStream {
            kind,
            codec: SharedStr::from(value("codec").to_ascii_lowercase()),
            width: value("width").parse::<u32>().ok(),
            height: value("height").parse::<u32>().ok(),
            channels: value("channels").parse::<u32>().ok(),
            extra: None,
        });
    }
    nfo.streams = streams.into_boxed_slice();
    nfo
}
// What every build in one scan shares: imported metadata, tag key, previous aspects, and NFO caches.
struct Context<'a> {
    imported: &'a Imported,
    tag_key: &'a str,
    nfos: &'a Nfos,
    // Primary image (path, tag) -> aspect ratio from the previous catalog, so
    // unchanged artwork skips opening and reading image headers on warm scans.
    prev_aspects: Map<(&'a Path, &'a str), f64>,
    inventory: bool,
    missing_nfo: std::sync::atomic::AtomicBool,
    fresh: Mutex<Nfos>,
    read: std::sync::atomic::AtomicUsize,
}
impl Context<'_> {
    // Reuse aspect ratio from `prev` when path and content tag match; else read header.
    fn aspect(&self, root: &Path, file: &Path, tag: &str) -> Option<f64> {
        if let Some(&ratio) = self.prev_aspects.get(&(file, tag)) {
            return Some(ratio);
        }
        aspect(root, &self.imported.art, file)
    }
    // Stat with lstat first. A symlink is never a file here and is never read.
    // An unchanged NFO is never opened again.
    fn nfo(&self, root: &Path, p: &Path) -> Option<Nfo> {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(p).ok().filter(|m| m.is_file())?;
        let (size, mtime) = (meta.len(), (meta.mtime(), meta.mtime_nsec()));
        let fresh = |c: &&Nfo| {
            c.size == size
                && c.mtime == mtime
                && c.version == NFO_VERSION
                && (!self.inventory || c.source.is_some())
        };
        // Fast path: check read-only previous NFO map before touching the shared mutex.
        if let Some(hit) = self.nfos.get(p).filter(fresh) {
            let mut map = self.fresh.lock().unwrap();
            map.entry(p.into()).or_insert_with(|| hit.clone());
            return Some(hit.clone());
        }
        if let Some(hit) = self.fresh.lock().unwrap().get(p).filter(fresh).cloned() {
            return Some(hit);
        }
        let xml = text(root, p).ok()?;
        self.read.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nfo = parse_metadata(&xml, size, mtime, self.inventory);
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
    pub fn data(&self) -> V {
        self.to_value(None)
    }
    // The smallest cap that shows the item.
    #[cfg(test)]
    pub fn strictness(&self) -> u32 {
        strictness(self.rating)
    }
    pub fn kind(&self) -> &'static str {
        self.kind.as_str()
    }
    pub(crate) fn allowed(&self, cap: Option<u32>) -> bool {
        self.kind == Kind::CollectionFolder
            || cap.is_none_or(|cap| matches!(self.rating, Rating::Known(score) if score <= cap))
    }
    fn is_folder(&self) -> bool {
        self.kind.is_folder()
    }
    fn runtime_ticks(&self) -> u64 {
        self.media.as_deref().map_or(0, |m| m.runtime_ticks)
    }
    fn image_path(&self, kind: ImageKind) -> Option<&PathBuf> {
        self.images.iter().find(|(k, _)| *k == kind).map(|(_, p)| p)
    }
    fn image_tag(&self, kind: ImageKind) -> Option<&str> {
        self.image_tags
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, t)| &**t)
    }
    fn set_image_tag(&mut self, kind: ImageKind, tag: Box<str>) {
        upsert_slice(&mut self.image_tags, kind, tag);
    }
    fn set_image_path(&mut self, kind: ImageKind, path: PathBuf) {
        upsert_slice(&mut self.images, kind, path);
    }
    fn blurhash(&self, kind: ImageKind, tag: &str) -> Option<&str> {
        self.blurhashes
            .iter()
            .find(|(k, t, _)| *k == kind && &**t == tag)
            .map(|(_, _, h)| &**h)
    }
    fn set_blurhash(&mut self, kind: ImageKind, tag: Box<str>, hash: Box<str>) {
        if let Some(slot) = self
            .blurhashes
            .iter_mut()
            .find(|(k, t, _)| *k == kind && *t == tag)
        {
            slot.2 = hash;
        } else {
            let mut v = self.blurhashes.to_vec();
            v.push((kind, tag, hash));
            self.blurhashes = v.into_boxed_slice();
        }
    }
    fn remove_blurhashes(&mut self, kind: ImageKind) {
        if self.blurhashes.iter().any(|(k, _, _)| *k == kind) {
            let v: Vec<_> = self
                .blurhashes
                .iter()
                .filter(|(k, _, _)| *k != kind)
                .cloned()
                .collect();
            self.blurhashes = v.into_boxed_slice();
        }
    }
    fn sub_path(&self, idx: usize) -> Option<&PathBuf> {
        self.subs.iter().find(|(i, _)| *i == idx).map(|(_, p)| p)
    }
    #[cfg(test)]
    fn to_value(&self, genre_ids: Option<&Map<SharedStr, Box<str>>>) -> V {
        serde_json::to_value(ItemSerialize {
            include_chapters: true,
            include_item_id: false,
            item: self,
            user_data: None,
            genre_ids,
        })
        .unwrap_or(V::Null)
    }
    pub(crate) fn to_value_with_user_data(&self, catalog: &Catalog, state: &auth::WatchState) -> V {
        serde_json::to_value(ItemSerialize {
            include_chapters: true,
            include_item_id: false,
            item: self,
            user_data: Some(UserDataOut::from_ref(&self.key, Some(state))),
            genre_ids: Some(&catalog.genre_ids),
        })
        .unwrap_or(V::Null)
    }
    fn restrict(&mut self, parent: &Item) {
        use Rating::*;
        let inherited =
            matches!(self.rating, Missing) && matches!(self.kind, Kind::Season | Kind::Episode);
        self.rating = match (self.rating, parent.rating) {
            // Seasons and episodes without their own rating tag inherit their
            // parent's rating (Kodi/Sonarr/Jellyfin rate shows in tvshow.nfo).
            // Explicit unrated or unrecognized tags (Unrated) never inherit.
            (Missing, ancestor) if matches!(self.kind, Kind::Season | Kind::Episode) => ancestor,
            // A missing ancestor supplies no extra restriction on a rated episode.
            (episode, Missing) if self.kind == Kind::Episode => episode,
            (Known(child), Known(ancestor)) => Known(child.max(ancestor)),
            _ => Unrated,
        };
        if inherited
            && matches!(self.rating, Known(_))
            && self.official_rating.is_empty()
            && !parent.official_rating.is_empty()
        {
            self.official_rating = parent.official_rating.clone();
        }
    }
}
fn upsert_slice<K: PartialEq + Clone, V: Clone>(slice: &mut Box<[(K, V)]>, key: K, val: V) {
    if let Some(slot) = slice.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = val;
    } else {
        let mut v = slice.to_vec();
        v.push((key, val));
        *slice = v.into_boxed_slice();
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
pub fn artwork_root(state: &Path) -> PathBuf {
    canonical(&art_dir(state)).unwrap_or_default()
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
        let items = fs::File::open(meta_path(state))
            .ok()
            .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok())
            .unwrap_or_default();
        let art = artwork_root(state);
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
    (h > 0).then_some(w as f64 / h as f64)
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
    kind: Kind,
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
        Kind::Series => "tvshow",
        Kind::Season => "season",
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
        .filter(|d| kind == Kind::Movie && dir != root && *d != root && d.starts_with(root));
    let nfo = [Some(own), Some(shared), outer.map(|d| d.join("movie.nfo"))]
        .into_iter()
        .flatten()
        .filter(|n| listed(n))
        .find_map(|n| {
            let metadata = ctx.nfo(root, &n);
            if ctx.inventory && metadata.is_none() {
                ctx.missing_nfo
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            metadata
        })
        .unwrap_or_default();
    let parse_u32 = |s: &Option<Box<str>>| s.as_deref().and_then(|v| v.parse::<u32>().ok());
    // Jellyfin stores a movie by its file or by its folder.
    let found = [Some(p), (!folder).then_some(dir), outer]
        .into_iter()
        .flatten()
        .find_map(|c| imported.get(c, kind.as_str()));
    let rated = nfo.mpaa.is_some() || nfo.ratingscore.is_some();
    // Score an imported rating exactly as an NFO rating.
    let label = if rated {
        nfo.mpaa.as_deref()
    } else {
        found
            .and_then(|m| m.rating.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let rating = match label.and_then(rating_score) {
        Some(score) => Rating::Known(score.max(parse_u32(&nfo.ratingscore).unwrap_or(0))),
        None if rated || label.is_some() => Rating::Unrated,
        None => Rating::Missing,
    };
    let k = key(p);
    let mut images = Vec::new();
    let mut image_tags = Vec::new();
    let mut blurhashes = Vec::new();
    let item_stem = stem(p);
    let mut name_buf = String::with_capacity(item_stem.len() + 16);
    for (img_kind, names) in [
        (ImageKind::Primary, &["poster", "folder", "thumb"][..]),
        (ImageKind::Backdrop, &["fanart", "backdrop"][..]),
        (ImageKind::Logo, &["logo", "clearlogo"][..]),
        (ImageKind::Thumb, &["thumb"][..]),
    ] {
        let label_str = img_kind.as_str();
        let mut local = None;
        // Check local directory entries directly without building PathBufs for misses.
        let mut try_base = |prefix: Option<&str>, base: &str| -> Option<PathBuf> {
            for ext in ["jpg", "png", "jpeg", "webp"] {
                name_buf.clear();
                if let Some(p) = prefix {
                    name_buf.push_str(p);
                    name_buf.push('-');
                }
                name_buf.push_str(base);
                name_buf.push('.');
                name_buf.push_str(ext);
                if files.contains(std::ffi::OsStr::new(&name_buf)) {
                    return Some(dir.join(&name_buf));
                }
            }
            None
        };
        for &n in names {
            if let Some(found_local) = try_base(Some(item_stem), n) {
                local = Some(found_local);
                break;
            }
        }
        if local.is_none() && img_kind == ImageKind::Primary && !folder {
            local = try_base(None, item_stem);
        }
        if local.is_none() {
            for &n in names {
                if let Some(found_local) = try_base(None, n) {
                    local = Some(found_local);
                    break;
                }
            }
        }
        let from_import = local.is_none();
        if let Some(file) = local.or_else(|| imported.image(found?.images.get(label_str)?)) {
            let tag = image_tag(&file, ctx.tag_key);
            // A Jellyfin BlurHash describes only the imported image, never a local sidecar.
            if from_import && let Some(hash) = found.and_then(|m| m.blurhashes.get(label_str)) {
                blurhashes.push((
                    img_kind,
                    tag.clone().into_boxed_str(),
                    hash.clone().into_boxed_str(),
                ));
            }
            image_tags.push((img_kind, tag.into_boxed_str()));
            images.push((img_kind, file));
        }
    }
    let genres: Box<[SharedStr]> = if !nfo.genres.is_empty() {
        nfo.genres.iter().map(|g| SharedStr::from(&**g)).collect()
    } else if let Some(m) = found {
        m.genres
            .iter()
            .map(|g| SharedStr::from(g.as_str()))
            .collect()
    } else {
        Box::default()
    };
    let measured_aspect = images
        .iter()
        .find(|(k, _)| *k == ImageKind::Primary)
        .and_then(|(_, p)| {
            let tag = image_tags
                .iter()
                .find(|(k, _)| *k == ImageKind::Primary)
                .map(|(_, t)| t.as_ref())
                .unwrap_or("");
            ctx.aspect(root, p, tag)
        });
    let (primary_aspect, primary_aspect_measured) = match measured_aspect {
        Some(ratio) => (ratio, true),
        None => (2. / 3., false),
    };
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
    let name = text_or(
        nfo.title.as_deref().unwrap_or_default(),
        found.and_then(|m| m.name.as_ref()),
    )
    .unwrap_or(fallback);
    // NFO <premiered> or <aired> (Kodi/Sonarr episode air date) first, else 1 January of year.
    let date = nfo
        .premiered
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(nfo.aired.as_deref())
        .unwrap_or_default();
    let premiered = chrono::NaiveDate::parse_from_str(date.get(..10).unwrap_or(""), "%Y-%m-%d")
        .ok()
        .filter(|d| YEARS.contains(&d.year()));
    let valid = |y: &u32| YEARS.contains(&(*y as i32));
    let year = parse_u32(&nfo.year)
        .filter(valid)
        .or(found.and_then(|m| m.year).filter(valid))
        .or(premiered.map(|d| d.year() as u32))
        // A Radarr-style file name, "Little Fockers (2010) Bluray-1080p", is the last resort for a movie.
        .or(file_year.filter(|_| kind == Kind::Movie));
    let premiere = release_date(premiered, year);
    let overview = text_or(
        nfo.plot.as_deref().unwrap_or_default(),
        found.and_then(|m| m.overview.as_ref()),
    )
    .unwrap_or_default()
    .into_boxed_str();
    let official_rating = label.map(SharedStr::from).unwrap_or_else(empty_str);
    let mut subs = Vec::new();
    let (media_info, index_number, parent_index_number) = if let Some((meta, probe)) = media {
        let mut streams = probe.streams.to_vec();
        let mut ticks = probe.ticks;
        if ticks == 0 {
            ticks = u64::from(parse_u32(&nfo.runtime).unwrap_or_default()) * 600_000_000
        }
        for s in &*nfo.streams {
            if !streams.iter().any(|x| x.kind == s.kind) {
                streams.push(s.clone())
            }
        }
        for file in files.iter().map(|n| dir.join(n)) {
            let e = ext(&file);
            if matches!(&*e, "vtt" | "srt")
                && (stem(&file) == stem(p) || stem(&file).starts_with(&format!("{}.", stem(p))))
            {
                let i = streams.len();
                let lang = stem(&file)
                    .strip_prefix(stem(p))
                    .unwrap()
                    .trim_start_matches('.');
                streams.push(MediaStream {
                    kind: StreamKind::Subtitle,
                    codec: SharedStr::from(e),
                    width: None,
                    height: None,
                    channels: None,
                    extra: Some(Box::new(StreamExtra {
                        language: Some(lang.into()),
                        is_external: Some(true),
                        is_text_subtitle: Some(true),
                        ..Default::default()
                    })),
                });
                subs.push((i, file));
            }
        }
        for s in &mut streams {
            s.codec = SharedStr::from(container::codec(&s.codec, None));
        }
        let size = meta.len();
        let bitrate = (ticks > 0).then(|| {
            (u128::from(size) * 80_000_000)
                .div_ceil(u128::from(ticks))
                .min(u128::from(u64::MAX)) as u64
        });
        let parsed = (kind == Kind::Episode)
            .then(|| episode_numbers(stem(p)))
            .flatten();
        let idx_num = parse_u32(&nfo.episode)
            .or(found.and_then(|m| m.index))
            .or(parsed.map(|n| n.1));
        let parent_idx_num = parse_u32(&nfo.season)
            .or(found.and_then(|m| m.parent_index))
            .or(parsed.map(|n| n.0));
        (
            Some(Box::new(MediaInfo {
                container: SharedStr::from(ext(p)),
                size,
                bitrate,
                runtime_ticks: ticks,
                streams: streams.into_boxed_slice(),
                chapters: probe.chapters.clone(),
            })),
            idx_num,
            parent_idx_num,
        )
    } else {
        (None, None, None)
    };
    Item {
        path: p.into(),
        root: root.into(),
        key: k,
        kind,
        collection: None,
        name: name.into_boxed_str(),
        parent_id: parent.into(),
        library_id: None,
        series_id: None,
        series_name: None,
        season_id: None,
        overview,
        year,
        premiere,
        genres,
        set: nfo.set.as_deref().map(SharedStr::from),
        original_genres: None,
        genre_hint: None,
        official_rating,
        primary_aspect,
        primary_aspect_measured,
        index_number,
        parent_index_number,
        image_tags: image_tags.into_boxed_slice(),
        blurhashes: blurhashes.into_boxed_slice(),
        parent_backdrop: None,
        media: media_info,
        images: images.into_boxed_slice(),
        subs: subs.into_boxed_slice(),
        rating,
        modified: media.and_then(|m| m.0.modified().ok()),
        search: Default::default(),
        slot: 0,
    }
}
fn contains_ascii_icase(hay: &str, needle: &[u8]) -> bool {
    hay.as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}
// Audio streams that may play by default: commentary only when nothing else exists.
fn main_audio(streams: &[MediaStream]) -> impl Iterator<Item = (usize, &MediaStream)> {
    let commentary = |s: &MediaStream| {
        s.extra.as_ref().is_some_and(|e| {
            e.is_commentary == Some(true)
                || e.title
                    .as_deref()
                    .is_some_and(|t| contains_ascii_icase(t, b"commentary"))
        })
    };
    let audio = || {
        streams
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == StreamKind::Audio)
    };
    let all = audio().all(|(_, s)| commentary(s));
    audio().filter(move |(_, s)| all || !commentary(s))
}
// Title or language, then Forced, then codec: "Commentary - Forced - SUBRIP".
struct SubtitleTitle<'a>(&'a MediaStream);
impl std::fmt::Display for SubtitleTitle<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let extra = self.0.extra.as_deref();
        let name = extra
            .and_then(|e| e.title.as_deref().or(e.language.as_deref()))
            .filter(|n| !n.is_empty() && *n != "und")
            .unwrap_or("Unknown");
        f.write_str(name)?;
        if extra.and_then(|e| e.is_forced).unwrap_or(false) {
            f.write_str(" - Forced")?;
        }
        if !self.0.codec.is_empty() {
            f.write_str(" - ")?;
            for c in self.0.codec.chars() {
                for u in c.to_uppercase() {
                    write!(f, "{u}")?;
                }
            }
        }
        Ok(())
    }
}
impl serde::Serialize for SubtitleTitle<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
const MEDIA: [&str; 7] = ["mp4", "mkv", "mov", "m4v", "webm", "avi", "ts"];
// Cold probes and directory walks in flight. Enough to hide NFS latency without flooding the server.
const WORKERS: usize = 8;
struct WalkedDir {
    files: Files,
    subdirs: Vec<PathBuf>,
    media: Vec<(PathBuf, fs::Metadata)>,
}
fn walk_one(dir: &Path, complete: &std::sync::atomic::AtomicBool) -> Option<WalkedDir> {
    let failed = || complete.store(false, std::sync::atomic::Ordering::Relaxed);
    let list = fs::read_dir(dir).inspect_err(|_| failed()).ok()?;
    // Skip hidden entries: remux temporaries, AppleDouble files, trash folders.
    let mut entries = list
        .filter_map(|e| e.inspect_err(|_| failed()).ok())
        .filter(|e| !e.file_name().as_encoded_bytes().starts_with(b"."))
        .filter_map(|e| {
            Some((
                e.file_name(),
                e.file_type().inspect_err(|_| failed()).ok()?,
                e,
            ))
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut files = Files::new();
    let mut subdirs = Vec::new();
    let mut media = Vec::new();
    for (name, ty, entry) in entries {
        if ty.is_dir() && ext(&dir.join(&name)) == "nfo" {
            failed();
        }
        if ty.is_dir() {
            subdirs.push(dir.join(name));
        } else if ty.is_file() {
            files.insert(name.clone());
            let p = dir.join(name);
            let suffix = ext(&p);
            // These formats are visible to the migration audit but absent from the player.
            if matches!(
                suffix.as_str(),
                "wmv" | "mpg" | "mpeg" | "m2ts" | "iso" | "vob" | "flv"
            ) {
                failed();
            }
            if MEDIA.contains(&suffix.as_str())
                && let Ok(meta) = entry.metadata().inspect_err(|_| failed())
            {
                media.push((p, meta));
            }
        } else {
            failed();
        }
    }
    Some(WalkedDir {
        files,
        subdirs,
        media,
    })
}
// List each directory once across a bounded worker pool. Never follow symlinks:
// they are neither descended nor listed, so every indexed path stays under the
// canonical root. Return false if `root` itself cannot be listed.
fn walk(
    root: &Path,
    dirs: &mut Dirs,
    media: &mut Vec<(PathBuf, fs::Metadata)>,
    complete: &std::sync::atomic::AtomicBool,
) -> bool {
    let Some(WalkedDir {
        files: root_files,
        subdirs: initial_subdirs,
        media: root_media,
    }) = walk_one(root, complete)
    else {
        return false;
    };
    dirs.insert(root.into(), root_files);
    media.extend(root_media);
    if initial_subdirs.is_empty() {
        return true;
    }
    use std::sync::Condvar;
    struct WalkGuard<'a> {
        queue: &'a Mutex<(Vec<PathBuf>, usize, bool)>,
        wake: &'a Condvar,
        done: bool,
    }
    impl WalkGuard<'_> {
        fn finish(mut self, subdirs: Vec<PathBuf>) {
            self.done = true;
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.1 -= 1;
            if !q.2 && !subdirs.is_empty() {
                q.0.extend(subdirs);
                self.wake.notify_all();
            } else if q.0.is_empty() && q.1 == 0 {
                self.wake.notify_all();
            }
        }
    }
    impl Drop for WalkGuard<'_> {
        fn drop(&mut self) {
            if self.done {
                return;
            }
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.2 = true;
            q.0.clear();
            q.1 = q.1.saturating_sub(1);
            self.wake.notify_all();
        }
    }
    let queue = Mutex::new((initial_subdirs, 0usize, false));
    let wake = Condvar::new();
    let out_dirs = Mutex::new(Vec::<(PathBuf, Files)>::new());
    let out_media = Mutex::new(Vec::<(PathBuf, fs::Metadata)>::new());
    let mut panic_payload = None;
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..WORKERS)
            .map(|_| {
                s.spawn(|| {
                    let mut local_dirs = Vec::new();
                    let mut local_media = Vec::new();
                    loop {
                        let dir = {
                            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if q.2 {
                                    break None;
                                }
                                if let Some(d) = q.0.pop() {
                                    q.1 += 1;
                                    break Some(d);
                                }
                                if q.1 == 0 {
                                    break None;
                                }
                                q = wake.wait(q).unwrap_or_else(|e| e.into_inner());
                            }
                        };
                        let Some(dir) = dir else { break };
                        let guard = WalkGuard {
                            queue: &queue,
                            wake: &wake,
                            done: false,
                        };
                        if let Some(WalkedDir {
                            files,
                            subdirs,
                            media: found_media,
                        }) = walk_one(&dir, complete)
                        {
                            local_dirs.push((dir, files));
                            local_media.extend(found_media);
                            guard.finish(subdirs);
                        } else {
                            guard.finish(Vec::new());
                        }
                    }
                    if !local_dirs.is_empty() {
                        out_dirs.lock().unwrap().extend(local_dirs);
                    }
                    if !local_media.is_empty() {
                        out_media.lock().unwrap().extend(local_media);
                    }
                })
            })
            .collect();
        for handle in handles {
            if let Err(err) = handle.join()
                && panic_payload.is_none()
            {
                panic_payload = Some(err);
            }
        }
    });
    if let Some(err) = panic_payload {
        std::panic::resume_unwind(err);
    }
    dirs.extend(out_dirs.into_inner().unwrap());
    media.extend(out_media.into_inner().unwrap());
    // Component-lexicographical order matches sorted depth-first traversal identically.
    media.sort_by(|a, b| a.0.components().cmp(b.0.components()));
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
// Deduplicate repeated catalog strings (genres, ratings, codecs, series IDs).
#[derive(Default)]
struct Intern(std::collections::HashSet<SharedStr>);
impl Intern {
    fn get(&mut self, s: &SharedStr) -> SharedStr {
        if s.is_empty() {
            return empty_str();
        }
        if let Some(existing) = self.0.get(s) {
            existing.clone()
        } else {
            self.0.insert(s.clone());
            s.clone()
        }
    }
    fn opt(&mut self, slot: &mut Option<SharedStr>) {
        if let Some(v) = slot {
            *v = self.get(v);
        }
    }
}
fn release_date(
    premiere: Option<chrono::NaiveDate>,
    year: Option<u32>,
) -> Option<chrono::NaiveDate> {
    premiere.or_else(|| chrono::NaiveDate::from_ymd_opt(year? as i32, 1, 1))
}

// The scanned items with lookups built once per scan, so a request touches
// only the items it can return.
#[derive(Default)]
pub struct Catalog {
    inventory: Option<inventory::Index>,
    items: Vec<Item>,
    // First position of each key.
    keys: Map<String, usize>,
    // Positions of each item kind (Movie, Series, Season, Episode, CollectionFolder).
    kinds: Map<&'static str, Vec<usize>>,
    // Positions of the seasons and of the episodes of each series.
    seasons: Map<SharedStr, Vec<usize>>,
    episodes: Map<SharedStr, Vec<usize>>,
    // Positions of the items with each folded genre.
    genres: Map<String, Vec<usize>>,
    // Positions of the movies in each NFO set, in release order.
    sets: Map<SharedStr, Vec<usize>>,
    // Precomputed Jellyfin genre IDs (first 32 hex chars of SHA-256).
    genre_ids: Map<SharedStr, Box<str>>,
}
impl Catalog {
    pub fn new(mut items: Vec<Item>) -> Self {
        let mut c = Self {
            keys: Map::with_capacity(items.len()),
            ..Default::default()
        };
        let mut intern = Intern::default();
        for (i, it) in items.iter_mut().enumerate() {
            it.slot = i;
            it.official_rating = intern.get(&it.official_rating);
            intern.opt(&mut it.library_id);
            intern.opt(&mut it.series_id);
            intern.opt(&mut it.series_name);
            intern.opt(&mut it.season_id);
            intern.opt(&mut it.set);
            if let Some(pb) = it.parent_backdrop.as_deref_mut() {
                pb.0 = intern.get(&pb.0);
                pb.1 = intern.get(&pb.1);
            }
            for g in &mut *it.genres {
                *g = intern.get(g);
                c.genre_ids
                    .entry(g.clone())
                    .or_insert_with(|| hash(g)[..32].into());
            }
            if let Some(media) = it.media.as_deref_mut() {
                media.container = intern.get(&media.container);
                for s in &mut *media.streams {
                    s.codec = intern.get(&s.codec);
                }
            }
            it.search = search::Entry::from_parts(
                &it.name,
                it.kind(),
                it.year,
                it.genres.iter().map(|g| &**g),
                it.series_name.as_deref(),
                &it.overview,
            );
            c.keys.entry(it.key.clone()).or_insert(i);
            let kind = it.kind();
            c.kinds.entry(kind).or_default().push(i);
            for g in it.genres.iter().map(|g| search::fold(g)) {
                let list = c.genres.entry(g).or_default();
                if list.last() != Some(&i) {
                    list.push(i)
                }
            }
            if let Some(set) = it.set.as_ref().filter(|_| it.kind == Kind::Movie) {
                c.sets.entry(set.clone()).or_default().push(i)
            }
            let index = match it.kind {
                Kind::Season => &mut c.seasons,
                Kind::Episode => &mut c.episodes,
                _ => continue,
            };
            if let Some(series) = &it.series_id {
                index.entry(series.clone()).or_default().push(i)
            }
        }
        items.shrink_to_fit();
        for v in c.sets.values_mut() {
            v.sort_by_key(|&i| {
                let movie = &items[i];
                (release_date(movie.premiere, movie.year), movie.year, i)
            });
        }
        for v in c
            .kinds
            .values_mut()
            .chain(c.seasons.values_mut())
            .chain(c.episodes.values_mut())
            .chain(c.genres.values_mut())
            .chain(c.sets.values_mut())
        {
            v.shrink_to_fit();
        }
        c.items = items;
        c
    }
    pub(crate) fn at(&self, k: &str) -> Option<usize> {
        self.keys.get(k).copied()
    }
    fn of_kind(&self, kind: &str) -> &[usize] {
        self.kinds.get(kind).map_or(&[], Vec::as_slice)
    }
    fn of<'a>(&'a self, index: &'a Map<SharedStr, Vec<usize>>, k: &str) -> Vec<&'a Item> {
        index
            .get(k)
            .into_iter()
            .flatten()
            .map(|&i| &self.items[i])
            .collect()
    }
    // The item, then every movie of its NFO set (itself included) in release order, then
    // items of its kind that share the most genres with it, then the rest of
    // its kind. Empty for an unknown key.
    fn similar<'a>(&'a self, k: &str) -> Box<dyn Iterator<Item = &'a Item> + 'a> {
        let Some(at) = self.at(k) else {
            return Box::new(std::iter::empty());
        };
        let item = &self.items[at];
        let kind = item.kind();
        let set: Vec<usize> = (item.set.as_ref())
            .and_then(|s| self.sets.get(s))
            .filter(|v| v.len() > 1)
            .cloned()
            .unwrap_or_default();
        let mut shared = Map::<usize, usize>::new();
        for g in item.genres.iter().map(|g| search::fold(g)) {
            for &i in self.genres.get(&g).into_iter().flatten() {
                if self.items[i].kind() == kind {
                    *shared.entry(i).or_default() += 1
                }
            }
        }
        shared.remove(&at);
        for i in &set {
            shared.remove(i);
        }
        let mut ranked = shared.into_iter().collect::<Vec<_>>();
        ranked.sort_unstable_by_key(|&(i, n)| (std::cmp::Reverse(n), i));
        let picked = ranked
            .iter()
            .map(|&(i, _)| i)
            .chain(set.iter().copied())
            .collect::<std::collections::HashSet<_>>();
        let rest = self
            .of_kind(kind)
            .iter()
            .copied()
            .filter(move |i| *i != at && !picked.contains(i));
        Box::new(
            std::iter::once(at)
                .chain(set)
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
    pub complete: bool,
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
#[cfg(test)]
pub fn scan(
    movies: &[PathBuf],
    shows: &[PathBuf],
    cache: &Probes,
    nfos: &Nfos,
    prev: &[Item],
    imported: &Imported,
    tag_key: &str,
) -> Scan {
    scan_libraries((movies, shows), cache, nfos, prev, imported, tag_key, false)
}

pub fn scan_libraries(
    (movies, shows): (&[PathBuf], &[PathBuf]),
    cache: &Probes,
    nfos: &Nfos,
    prev: &[Item],
    imported: &Imported,
    tag_key: &str,
    inventory: bool,
) -> Scan {
    let walk_complete = std::sync::atomic::AtomicBool::new(true);
    let mut out = Scan {
        complete: true,
        items: vec![],
        probes: Probes::new(),
        nfos: Nfos::new(),
        probed: 0,
        nfo_read: 0,
        unreadable: 0,
    };
    let mut prev_aspects: Map<(&Path, &str), f64> = Map::new();
    for it in prev {
        if it.primary_aspect_measured
            && let (Some(p), Some(t)) = (
                it.image_path(ImageKind::Primary),
                it.image_tag(ImageKind::Primary),
            )
        {
            prev_aspects.insert((p.as_path(), t), it.primary_aspect);
        }
    }
    let ctx = Context {
        inventory,
        imported,
        tag_key,
        nfos,
        prev_aspects,
        missing_nfo: Default::default(),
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
                out.complete = false;
                continue;
            }
            let (mut dirs, mut media) = (Map::new(), vec![]);
            let found = meta.ok().and_then(|_| root.canonicalize().ok());
            let Some(root) = found.filter(|r| walk(r, &mut dirs, &mut media, &walk_complete))
            else {
                out.unreadable += 1;
                if let Some(root) = canonical(root) {
                    for it in prev.iter().filter(|i| i.root == root) {
                        let mut copy = it.clone();
                        if let Some(genres) = copy.original_genres.take() {
                            copy.genres = genres;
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
            // A readable empty mount point cannot prove that titles are missing.
            // The import folder on the mounted disk can.
            out.complete &= !media.is_empty()
                || fs::symlink_metadata(root.join(".staging")).is_ok_and(|m| m.is_dir());
            let root = &root;
            let lib = key(root);
            let lib_arc = SharedStr::from(lib.as_str());
            let mut view = build(root, root, Kind::CollectionFolder, "", &dirs, None, &ctx);
            view.collection = Some(if tv {
                CollectionType::TvShows
            } else {
                CollectionType::Movies
            });
            let at = out.items.len();
            push(&mut out, &mut index, view);
            let kind = if tv { Kind::Episode } else { Kind::Movie };
            let built = parallel(&media, |(p, meta)| {
                let (probe, fresh) = probe(root, p, meta, cache);
                let mut it = build(root, p, kind, &lib, &dirs, Some((meta, &probe)), &ctx);
                if tv && it.parent_index_number.is_none() {
                    let season = p
                        .parent()
                        .unwrap()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    it.parent_index_number = Some(
                        season
                            .strip_prefix("season")
                            .and_then(|n| n.trim().parse::<u32>().ok())
                            .unwrap_or(1),
                    );
                }
                (it, probe, fresh)
            });
            // Pre-build unique Series and Season folders in parallel across WORKERS threads.
            let mut built_folders: Map<String, Item> = Map::new();
            if tv {
                struct FolderJob {
                    sk: String,
                    dir: PathBuf,
                    series: PathBuf,
                    kind: Kind,
                    parent: String,
                    sid: SharedStr,
                    season_num: u32,
                }
                let mut seen_folders = std::collections::HashSet::<String>::new();
                let mut folder_jobs = Vec::<FolderJob>::new();
                for ((p, _), (it, _, _)) in media.iter().zip(&built) {
                    let dir = p.parent().unwrap();
                    let rel = p.strip_prefix(root).unwrap();
                    if rel.components().count() < 2 {
                        continue;
                    }
                    let series = root.join(rel.iter().next().unwrap());
                    let sid = key(&series);
                    let sid_arc = SharedStr::from(sid.as_str());
                    let season_num = it.parent_index_number.unwrap();
                    if !index.contains_key(&sid) && seen_folders.insert(sid.clone()) {
                        folder_jobs.push(FolderJob {
                            sk: sid.clone(),
                            dir: series.clone(),
                            series: series.clone(),
                            kind: Kind::Series,
                            parent: lib.clone(),
                            sid: sid_arc.clone(),
                            season_num: 0,
                        });
                    }
                    let season_sk = hash(&format!("{sid}/{season_num}"))[..32].to_owned();
                    if !index.contains_key(&season_sk) && seen_folders.insert(season_sk.clone()) {
                        folder_jobs.push(FolderJob {
                            sk: season_sk,
                            dir: dir.to_path_buf(),
                            series,
                            kind: Kind::Season,
                            parent: sid,
                            sid: sid_arc,
                            season_num,
                        });
                    }
                }
                let folders = parallel(&folder_jobs, |job| {
                    let mut folder =
                        build(root, &job.dir, job.kind, &job.parent, &dirs, None, &ctx);
                    folder.key = job.sk.clone();
                    folder.library_id = Some(lib_arc.clone());
                    if job.kind == Kind::Season {
                        folder.series_id = Some(job.sid.clone());
                        folder.index_number = Some(job.season_num);
                        if folder
                            .image_path(ImageKind::Primary)
                            .is_none_or(|p| !p.starts_with(root) || job.dir == job.series)
                            && let Some(file) =
                                season_poster(&job.series, u64::from(job.season_num), &dirs)
                        {
                            let tag = image_tag(&file, ctx.tag_key);
                            if let Some(ratio) = ctx.aspect(root, &file, &tag) {
                                folder.primary_aspect = ratio;
                                folder.primary_aspect_measured = true;
                            } else {
                                folder.primary_aspect_measured = false;
                            }
                            folder.set_image_tag(ImageKind::Primary, tag.into_boxed_str());
                            folder.remove_blurhashes(ImageKind::Primary);
                            folder.set_image_path(ImageKind::Primary, file);
                        }
                    }
                    (job.sk.clone(), folder)
                });
                built_folders.extend(folders);
            }
            for ((p, _), (mut it, probe, fresh)) in media.into_iter().zip(built) {
                out.probed += usize::from(fresh);
                out.probes.insert(p.clone(), probe);
                it.library_id = Some(lib_arc.clone());
                if tv {
                    let rel = p.strip_prefix(root).unwrap();
                    // An episode directly under the root has no series folder.
                    if rel.components().count() < 2 {
                        out.complete = false;
                        continue;
                    }
                    let series = root.join(rel.iter().next().unwrap());
                    let sid = key(&series);
                    let sid_arc = SharedStr::from(sid.as_str());
                    let season_num = it.parent_index_number.unwrap();
                    for (kind, sk) in [
                        (Kind::Series, sid.clone()),
                        (
                            Kind::Season,
                            hash(&format!("{sid}/{season_num}"))[..32].to_owned(),
                        ),
                    ] {
                        if !index.contains_key(&sk)
                            && let Some(mut folder) = built_folders.remove(&sk)
                        {
                            if kind == Kind::Season {
                                folder.restrict(&out.items[index[&sid]]);
                            }
                            push(&mut out, &mut index, folder);
                        }
                        let folder = &out.items[index[&sk]];
                        if kind == Kind::Series {
                            it.series_id = Some(sid_arc.clone());
                            it.series_name = Some(SharedStr::from(&*folder.name));
                        } else {
                            it.restrict(folder);
                            it.season_id = Some(SharedStr::from(sk.as_str()));
                            it.parent_id = sk.into_boxed_str();
                        }
                    }
                    // Players fall back to the series backdrop. Link it only when
                    // every user who may see the episode may also see the series.
                    let series = &out.items[index[&sid]];
                    if let Some(btag) = series.image_tag(ImageKind::Backdrop)
                        && strictness(series.rating) <= strictness(it.rating)
                    {
                        let btag_box: Box<str> = btag.into();
                        let bhash = series
                            .blurhash(ImageKind::Backdrop, btag)
                            .map(Box::<str>::from);
                        it.parent_backdrop = Some(Box::new((sid_arc, SharedStr::from(btag))));
                        if let Some(h) = bhash {
                            it.set_blurhash(ImageKind::Backdrop, btag_box, h);
                        }
                    }
                }
                push(&mut out, &mut index, it)
            }
            cover(&mut out.items[at..], root, &ctx);
        }
    }
    out.complete &= walk_complete.into_inner() && !ctx.missing_nfo.into_inner();
    out.nfos = ctx.fresh.into_inner().unwrap();
    out.nfo_read = ctx.read.into_inner();
    out
}
// `items` is a library view, then its titles. A view without its own artwork
// borrows it from the first title with score 0 (G, TV-G, TV-Y), preferring a
// backdrop for the wide tile. Every user sees the view, so 0 is the strictest
// cap a user can have. Artwork of an unrated or higher-rated title is never used.
fn cover(items: &mut [Item], root: &Path, ctx: &Context) {
    let Some((view, titles)) = items.split_first_mut() else {
        return;
    };
    let pick = titles
        .iter()
        .filter(|i| matches!(i.kind, Kind::Movie | Kind::Series))
        .filter(|i| matches!(i.rating, Rating::Known(0)))
        .filter_map(|i| {
            let from = [ImageKind::Backdrop, ImageKind::Primary]
                .into_iter()
                .find(|l| i.image_path(*l).is_some())?;
            Some((i, from))
        })
        .min_by_key(|(_, from)| *from != ImageKind::Backdrop);
    let Some((pick, from)) = pick else {
        return;
    };
    let file = pick.image_path(from).unwrap().clone();
    let tag = pick.image_tag(from).map(Box::<str>::from);
    let blur = tag
        .as_deref()
        .and_then(|t| pick.blurhash(from, t))
        .map(Box::<str>::from);
    let pick_primary_aspect =
        (from == ImageKind::Primary && pick.primary_aspect_measured).then_some(pick.primary_aspect);
    for label in [ImageKind::Primary, ImageKind::Backdrop] {
        if view.image_path(label).is_some()
            || (label == ImageKind::Backdrop && from != ImageKind::Backdrop)
        {
            continue;
        }
        view.set_image_path(label, file.clone());
        if let Some(ref t) = tag {
            view.set_image_tag(label, t.clone());
            if let Some(ref h) = blur {
                view.set_blurhash(label, t.clone(), h.clone());
            }
        }
        if label == ImageKind::Primary {
            let ratio = pick_primary_aspect.or_else(|| {
                let t = tag.as_deref().unwrap_or("");
                ctx.aspect(root, &file, t)
            });
            if let Some(ratio) = ratio {
                view.primary_aspect = ratio;
                view.primary_aspect_measured = true;
            } else {
                view.primary_aspect_measured = false;
            }
        }
    }
}
// Bump when cache format or probe output changes so old entries are discarded.
const CACHE_VERSION: u32 = 2;
const LEGACY_CACHE_VERSION: u32 = 1;
#[derive(Serialize, Deserialize)]
struct Cache<I, P, N> {
    version: u32,
    items: I,
    probes: P,
    // Absent from caches written before NFO caching.
    #[serde(default)]
    nfos: N,
}
// Legacy v1 cache records from before typed catalog structs, so upgrading to v2
// serves existing items immediately without re-probing unchanged files or NFOs.
// Each record converts on the fly during deserialization so the full legacy JSON
// tree is never materialized in memory at once.
#[derive(Deserialize)]
struct V1Item {
    genre_hint: Option<Box<str>>,
    path: PathBuf,
    root: PathBuf,
    key: String,
    data: V,
    #[serde(default)]
    images: Map<String, PathBuf>,
    #[serde(default)]
    subs: Map<usize, PathBuf>,
    rating: Rating,
    modified: Option<std::time::SystemTime>,
}
#[derive(Deserialize)]
struct V1Probe {
    size: u64,
    mtime: (i64, i64),
    streams: Vec<V>,
    ticks: u64,
    #[serde(default)]
    chapters: Vec<V>,
    #[serde(default)]
    version: u32,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct V1Nfo {
    size: u64,
    mtime: (i64, i64),
    fields: Map<String, String>,
    genres: Vec<String>,
    streams: Vec<V>,
    version: u32,
}
#[derive(Deserialize)]
#[serde(try_from = "V1Item")]
struct ConvertedItem(Item);
impl TryFrom<V1Item> for ConvertedItem {
    type Error = &'static str;
    fn try_from(v: V1Item) -> std::result::Result<Self, Self::Error> {
        Item::try_from_v1(v).map(Self)
    }
}
#[derive(Deserialize)]
#[serde(try_from = "V1Probe")]
struct ConvertedProbe(Probe);
impl TryFrom<V1Probe> for ConvertedProbe {
    type Error = &'static str;
    fn try_from(v: V1Probe) -> std::result::Result<Self, Self::Error> {
        let streams = v
            .streams
            .iter()
            .map(MediaStream::from_value)
            .collect::<Option<Box<[_]>>>()
            .ok_or("invalid v1 probe stream")?;
        let chapters = v
            .chapters
            .iter()
            .map(Chapter::from_value)
            .collect::<Option<Box<[_]>>>()
            .ok_or("invalid v1 probe chapter")?;
        Ok(Self(Probe {
            size: v.size,
            mtime: v.mtime,
            streams,
            ticks: v.ticks,
            chapters,
            version: v.version,
        }))
    }
}
#[derive(Deserialize)]
#[serde(try_from = "V1Nfo")]
struct ConvertedNfo(Nfo);
impl TryFrom<V1Nfo> for ConvertedNfo {
    type Error = &'static str;
    fn try_from(v: V1Nfo) -> std::result::Result<Self, Self::Error> {
        let streams = v
            .streams
            .iter()
            .map(MediaStream::from_value)
            .collect::<Option<Box<[_]>>>()
            .ok_or("invalid v1 nfo stream")?;
        let mut nfo = Nfo {
            size: v.size,
            mtime: v.mtime,
            genres: v.genres.into_iter().map(String::into_boxed_str).collect(),
            streams,
            version: v.version,
            ..Default::default()
        };
        for (k, val) in v.fields {
            nfo.set_field(&k, val.into_boxed_str());
        }
        Ok(Self(nfo))
    }
}
impl Item {
    fn try_from_v1(v: V1Item) -> std::result::Result<Self, &'static str> {
        let data = v.data;
        let kind = data["Type"]
            .as_str()
            .and_then(Kind::parse)
            .ok_or("invalid v1 item type")?;
        let collection = match data["CollectionType"].as_str() {
            Some("movies") => Some(CollectionType::Movies),
            Some("tvshows") => Some(CollectionType::TvShows),
            Some(_) => return Err("invalid v1 collection type"),
            None => None,
        };
        let u32_of = |k: &str| data[k].as_u64().and_then(|n| u32::try_from(n).ok());
        let arc_of = |k: &str| data[k].as_str().map(SharedStr::from);
        let premiere = data["PremiereDate"]
            .as_str()
            .and_then(|s| s.get(..10))
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        let genres: Box<[SharedStr]> = data["Genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .map(SharedStr::from)
            .collect();
        let image_tags: Box<[(ImageKind, Box<str>)]> = data["ImageTags"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, val)| Some((ImageKind::parse(k)?, val.as_str()?.into())))
            .collect();
        let blurhashes: Box<[BlurHash]> = data["ImageBlurHashes"]
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(k, inner)| {
                let kind = ImageKind::parse(k);
                inner
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(move |(tag, hash)| {
                        Some((kind?, Box::<str>::from(tag.as_str()), hash.as_str()?.into()))
                    })
            })
            .collect();
        let parent_backdrop = data["ParentBackdropItemId"].as_str().and_then(|pid| {
            let tag = data["ParentBackdropImageTags"]
                .as_array()?
                .first()?
                .as_str()?;
            Some(Box::new((SharedStr::from(pid), SharedStr::from(tag))))
        });
        let chapters = match data["Chapters"].as_array() {
            Some(arr) => arr
                .iter()
                .map(Chapter::from_value)
                .collect::<Option<Box<[_]>>>()
                .ok_or("invalid v1 item chapter")?,
            None => Box::default(),
        };
        let media = match data["MediaSources"].as_array().and_then(|a| a.first()) {
            Some(src) => {
                let raw_streams = src["MediaStreams"]
                    .as_array()
                    .or_else(|| data["MediaStreams"].as_array())
                    .ok_or("missing v1 media streams")?;
                let streams = raw_streams
                    .iter()
                    .map(MediaStream::from_value)
                    .collect::<Option<Box<[_]>>>()
                    .ok_or("invalid v1 media stream")?;
                let container = src["Container"]
                    .as_str()
                    .ok_or("missing v1 media container")?;
                let size = src["Size"].as_u64().ok_or("missing v1 media size")?;
                let runtime_ticks = src["RunTimeTicks"]
                    .as_u64()
                    .ok_or("missing v1 media runtime")?;
                Some(Box::new(MediaInfo {
                    container: SharedStr::from(container),
                    size,
                    bitrate: src["Bitrate"].as_u64(),
                    runtime_ticks,
                    streams,
                    chapters,
                }))
            }
            None => None,
        };
        let images: Box<[(ImageKind, PathBuf)]> = v
            .images
            .into_iter()
            .filter_map(|(k, p)| Some((ImageKind::parse(&k)?, p)))
            .collect();
        let subs: Box<[(usize, PathBuf)]> = v.subs.into_iter().collect();
        Ok(Self {
            path: v.path,
            root: v.root,
            key: v.key,
            kind,
            collection,
            name: data["Name"].as_str().unwrap_or("").into(),
            parent_id: data["ParentId"].as_str().unwrap_or("").into(),
            library_id: arc_of("LibraryId"),
            series_id: arc_of("SeriesId"),
            series_name: arc_of("SeriesName"),
            season_id: arc_of("SeasonId"),
            overview: data["Overview"].as_str().unwrap_or("").into(),
            year: u32_of("ProductionYear"),
            premiere,
            genres,
            set: None,
            original_genres: None,
            genre_hint: v.genre_hint,
            official_rating: arc_of("OfficialRating").unwrap_or_else(empty_str),
            primary_aspect: data["PrimaryImageAspectRatio"].as_f64().unwrap_or(2. / 3.),
            primary_aspect_measured: false,
            index_number: u32_of("IndexNumber"),
            parent_index_number: u32_of("ParentIndexNumber"),
            image_tags,
            blurhashes,
            parent_backdrop,
            media,
            images,
            subs,
            rating: v.rating,
            modified: v.modified,
            search: Default::default(),
            slot: 0,
        })
    }
}
pub fn cache_path(state: &Path) -> PathBuf {
    let mut path = state.as_os_str().to_owned();
    path.push(".library");
    path.into()
}
// Peek `"version":N` in the leading bytes so v1 caches skip a failed v2 pass.
fn peek_cache_version(file: &mut fs::File) -> Option<u32> {
    use std::io::{Read, Seek};
    let mut head = [0u8; 64];
    let n = file.read(&mut head).ok()?;
    let _ = file.rewind();
    let s = std::str::from_utf8(&head[..n]).ok()?;
    let rest = s.split_once("\"version\"")?.1.trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}
// Open and read either the v2 or v1 cache schema without duplicating dispatch logic.
fn read_cache<T>(
    state: &Path,
    read_v2: impl Fn(&mut fs::File) -> Option<T>,
    read_v1: impl Fn(&mut fs::File) -> Option<T>,
) -> Option<T> {
    use std::io::Seek;
    let mut file = fs::File::open(cache_path(state)).ok()?;
    let version = peek_cache_version(&mut file);
    if version == Some(LEGACY_CACHE_VERSION) {
        return read_v1(&mut file);
    }
    if let Some(hit) = read_v2(&mut file) {
        return Some(hit);
    }
    if version.is_none() {
        file.rewind().ok()?;
        return read_v1(&mut file);
    }
    None
}
// A missing, corrupt or older cache yields nothing, and the next scan rebuilds it.
// Items load only if their root is a configured root, canonicalized now.
// Probes and NFO caches are skipped on boot and streamed only during a scan.
// Version 1 caches from older releases are upgraded seamlessly on first read.
pub fn load_items(cfg: &Config, tag_key: &str) -> Vec<Item> {
    let Some(mut items) = read_cache(
        &cfg.state,
        |file| {
            serde_json::from_reader::<
                _,
                Cache<Vec<Item>, serde::de::IgnoredAny, serde::de::IgnoredAny>,
            >(std::io::BufReader::with_capacity(64 << 10, file))
            .ok()
            .filter(|c| c.version == CACHE_VERSION)
            .map(|c| c.items)
        },
        |file| {
            serde_json::from_reader::<
                _,
                Cache<Vec<ConvertedItem>, serde::de::IgnoredAny, serde::de::IgnoredAny>,
            >(std::io::BufReader::with_capacity(64 << 10, file))
            .ok()
            .filter(|c| c.version == LEGACY_CACHE_VERSION)
            .map(|c| c.items.into_iter().map(|x| x.0).collect())
        },
    ) else {
        return Default::default();
    };
    let roots = cfg
        .movies
        .iter()
        .chain(&cfg.shows)
        .filter_map(|r| canonical(r))
        .collect::<Vec<_>>();
    items.retain(|i| roots.contains(&i.root) && i.path.starts_with(&i.root));

    // Both cache formats can contain predictable pre-upgrade tags. Rebuild them
    // in parallel before publishing the catalog, even if the next scan cannot read a root.
    let rebuilt = parallel(&items, |item| {
        item.images
            .iter()
            .map(|(kind, file)| (*kind, image_tag(file, tag_key).into_boxed_str()))
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });
    let mut backdrops = Map::new();
    for (item, tags) in items.iter_mut().zip(rebuilt) {
        let old_primary = item.image_tag(ImageKind::Primary);
        let new_primary = tags
            .iter()
            .find(|(k, _)| *k == ImageKind::Primary)
            .map(|(_, t)| &**t);
        if old_primary != new_primary {
            item.primary_aspect_measured = false;
        }
        item.image_tags = tags;
        if item.kind == Kind::Series
            && let Some(tag) = item.image_tag(ImageKind::Backdrop)
        {
            backdrops.insert(item.key.clone(), SharedStr::from(tag));
        }
    }
    for item in &mut items {
        // Episodes can inherit the series backdrop and its BlurHash.
        let parent = item
            .parent_backdrop
            .as_deref()
            .and_then(|(id, _)| backdrops.get(id.as_ref()));
        for (kind, tag, _) in &mut item.blurhashes {
            if *kind == ImageKind::Backdrop
                && let Some(current) = parent
            {
                *tag = Box::from(&**current);
            } else if let Some((_, current)) = item.image_tags.iter().find(|(k, _)| k == kind) {
                *tag = current.clone();
            }
        }
        item.parent_backdrop = item
            .parent_backdrop
            .take()
            .zip(parent)
            .map(|(mut pair, tag)| {
                pair.1 = tag.clone();
                pair
            });
    }
    items
}
// Load only the probe and NFO caches for a scan, skipping saved items.
pub fn load_scan_caches(cfg: &Config) -> (Probes, Nfos) {
    read_cache(
        &cfg.state,
        |file| {
            serde_json::from_reader::<_, Cache<serde::de::IgnoredAny, Probes, Nfos>>(
                std::io::BufReader::with_capacity(64 << 10, file),
            )
            .ok()
            .filter(|c| c.version == CACHE_VERSION)
            .map(|c| (c.probes, c.nfos))
        },
        |file| {
            serde_json::from_reader::<
                _,
                Cache<
                    serde::de::IgnoredAny,
                    Map<PathBuf, ConvertedProbe>,
                    Map<PathBuf, ConvertedNfo>,
                >,
            >(std::io::BufReader::with_capacity(64 << 10, file))
            .ok()
            .filter(|c| c.version == LEGACY_CACHE_VERSION)
            .map(|c| {
                (
                    c.probes.into_iter().map(|(k, v)| (k, v.0)).collect(),
                    c.nfos.into_iter().map(|(k, v)| (k, v.0)).collect(),
                )
            })
        },
    )
    .unwrap_or_default()
}
#[cfg(all(test, feature = "jellyfin-import"))]
pub fn load(cfg: &Config, tag_key: &str) -> (Vec<Item>, Probes, Nfos) {
    let (probes, nfos) = load_scan_caches(cfg);
    (load_items(cfg, tag_key), probes, nfos)
}
// Stream to a private temporary file, then rename over the cache.
pub fn save(cfg: &Config, scan: &Scan) -> std::io::Result<()> {
    let cache = Cache {
        version: CACHE_VERSION,
        items: &scan.items,
        probes: &scan.probes,
        nfos: &scan.nfos,
    };
    write_private_with(&cache_path(&cfg.state), true, |file| {
        use std::io::Write;
        let mut out = std::io::BufWriter::with_capacity(64 << 10, file);
        serde_json::to_writer(&mut out, &cache)?;
        out.flush()
    })
}
// Atomic 0600 write: a private temporary file renamed over `path`.
#[cfg(feature = "jellyfin-import")]
pub fn write_private(path: &Path, body: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    write_private_with(path, true, |file| file.write_all(body))
}
// Atomic 0600 write for rebuildable caches (thumb-cache, subtitle-cache):
// skip fsync so cache population never stalls the disk journal or HTTP path.
fn write_cache_private(path: &Path, body: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    write_private_with(path, false, |file| file.write_all(body))
}
fn write_private_with(
    path: &Path,
    sync: bool,
    write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}", id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let res = write(&mut file)
        .and_then(|_| if sync { file.sync_all() } else { Ok(()) })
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
fn negotiate<'a>(item: &'a Item, r: &Call) -> Option<MediaSourceDto<'a>> {
    let b = &r.body;
    if prop(b, "EnableDirectPlay").is_some_and(|v| v != true)
        || r.q
            .get("enabledirectplay")
            .is_some_and(|s| !s.eq_ignore_ascii_case("true") && s != "1")
    {
        return None;
    }
    let media = item.media.as_deref()?;
    if (!r.get("mediasourceid").is_empty() && item.key != r.get("mediasourceid"))
        || prop(b, "MediaSourceId")
            .and_then(V::as_str)
            .is_some_and(|v| !v.is_empty() && item.key != v)
    {
        return None;
    }
    let streams = &*media.streams;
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
    let of = |kind: StreamKind| {
        streams
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.kind == kind)
    };
    let video = match requested("videostreamindex")? {
        Some(n) => Some(of(StreamKind::Video).find(|&(i, _)| i as i64 == n)?.1),
        None => of(StreamKind::Video).next().map(|(_, s)| s),
    };
    let vc = video.map_or("", |v| &*v.codec);
    let accepts = |list: &str, v: &str| {
        list.is_empty() || list.split(',').any(|x| x.trim().eq_ignore_ascii_case(v))
    };
    // Dolby Vision without a compatible base layer needs a client that names a
    // Dolby Vision codec, or VideoRangeType DOVI in a codec profile condition.
    let range = video
        .and_then(|v| v.extra.as_deref())
        .and_then(|e| e.video_range_type.as_deref())
        .unwrap_or("");
    let dv_only = range == "DOVI";
    let dv_names: &[&str] = match vc {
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
        dv || accepts(list, vc)
    };
    let container = &*media.container;
    if !accepts(r.get("container"), container) || !video_ok(r.get("videocodec")) {
        return None;
    }
    if let Some(v) = r.q.get("maxwidth")
        && u64::from(video?.width?) > v.parse::<u64>().ok()?
    {
        return None;
    }
    if let Some(v) = r.q.get("maxheight")
        && u64::from(video?.height?) > v.parse::<u64>().ok()?
    {
        return None;
    }
    if let Some(max) = r.q.get("maxstreamingbitrate")
        && media.bitrate? > max.parse::<u64>().ok()?
    {
        return None;
    }
    if let Some(max) = prop(b, "maxstreamingbitrate").filter(|v| !v.is_null())
        && media.bitrate? > max.as_u64()?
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
    let fits = |s: &MediaStream| {
        playable(&s.codec)
            && channels.is_none_or(|max| {
                max.is_some_and(|max| s.channels.is_some_and(|n| u64::from(n) <= max))
            })
    };
    // A requested audio stream must fit. Otherwise take the first that fits,
    // so a client that cannot play track 0 still plays a later track.
    let audio_idx = match requested("audiostreamindex")? {
        Some(n) => Some(
            of(StreamKind::Audio)
                .find(|&(i, _)| i as i64 == n)
                .filter(|(_, s)| fits(s))?
                .0,
        ),
        None if of(StreamKind::Audio).next().is_none() => playable("").then_some(None)?,
        None => Some(main_audio(&media.streams).find(|(_, s)| fits(s))?.0),
    };
    Some(MediaSourceDto::new(item, media, audio_idx))
}
// Bytes per file read. The 4 KiB default cost a thread hop per read and capped
// one stream near 3 Gbps; larger than this only adds memory per stream.
const CHUNK: usize = 256 << 10;
async fn stream(it: &Item, r: &Call) -> Result {
    let (root, path) = (it.root.clone(), it.path.clone());
    let (std_file, meta) = tokio::task::spawn_blocking(move || {
        let file = open(&root, &path)?;
        let meta = file.metadata().map_err(|_| ERR)?;
        Ok::<_, Code>((file, meta))
    })
    .await
    .map_err(|_| ERR)??;
    let mut file = tokio::fs::File::from_std(std_file);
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
// Per-client cache-miss decode budget per minute; cache hits are unlimited.
pub(crate) const ART_MISSES: usize = 120;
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
    misses: auth::Limiter,
    cache: Arc<Mutex<ArtCache>>,
    inflight: InFlight,
    disk: Option<Arc<Thumbs>>,
    #[cfg(test)]
    pub(crate) decodes: std::sync::atomic::AtomicUsize,
    // Tests hold this to keep a decode running.
    #[cfg(test)]
    pub(crate) gate: Arc<tokio::sync::Mutex<()>>,
}
fn art_cache_key(
    path: &Path,
    meta: &fs::Metadata,
    w: Option<usize>,
    h: Option<usize>,
    out: Option<(image::ImageFormat, &'static str)>,
) -> (Option<usize>, Option<usize>, String) {
    use std::os::unix::fs::MetadataExt;
    // Requests that must give the same output share a key: no size means
    // the largest, sizes past ART_MAX are ART_MAX, and unknown formats are JPEG.
    let side = |n: Option<usize>| n.unwrap_or(usize::MAX).clamp(1, ART_MAX as usize);
    let (w, h) = (Some(side(w)), Some(side(h)));
    // The source path, device, inode, size and mtime name its version: a
    // replaced file or changed mount never reuses an entry. Cached results skip
    // even the header read. Version 3 drops cached output that flattened
    // transparency. PNG output and JPEG sources keep version 2.
    let jpeg = matches!(ext(path).as_str(), "jpg" | "jpeg");
    let png = out.is_some_and(|(f, _)| f == image::ImageFormat::Png);
    let k = hash(&format!(
        "v{}\n{}\n{}:{}\n{}\n{}.{}\n{w:?}x{h:?}\n{:?}",
        if png || jpeg { 2 } else { 3 },
        path.display(),
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        out.map(|o| o.1)
    ))[..32]
        .to_owned();
    (w, h, k)
}
impl Art {
    pub fn new(state: &Path) -> Self {
        let disk = Thumbs::open(thumb_dir(state), THUMB_CACHE);
        Self {
            jobs: Arc::new(tokio::sync::Semaphore::new(ART_JOBS)),
            misses: Default::default(),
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
        if write_cache_private(&self.dir.join(name), data).is_err() {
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
    pub(crate) async fn logo(
        &self,
        k: String,
        data: Bytes,
        w: u32,
        h: u32,
        fmt: &str,
        ip: IpAddr,
    ) -> Result {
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
        self.misses.hit(ip, ART_MISSES)?;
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
        ip: IpAddr,
    ) -> Result {
        let meta = file.metadata().map_err(|_| MISS)?;
        let out = (!fmt.is_empty()).then(|| art_format(fmt));
        let (w, h, k) = art_cache_key(path, &meta, w, h, out);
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
        self.misses.hit(ip, ART_MISSES)?;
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
    let kind = ImageKind::parse(label).ok_or(MISS)?;
    let file = item.image_path(kind).ok_or(MISS)?.clone();
    // Jellyfin's fill size may exceed one side of the box, so one side is enough.
    let w = r.num("width").or(r.num("maxwidth")).or(r.num("fillwidth"));
    let h = r
        .num("height")
        .or(r.num("maxheight"))
        .or(r.num("fillheight").filter(|_| w.is_none()));
    let fmt = r.get("format").to_lowercase();
    let tag = r.get("tag");
    let tag_matches = !tag.is_empty() && item.image_tag(kind) == Some(tag);
    let img_root = image_root(&item.root, &a.artwork, &file).to_path_buf();
    let open_path = file.clone();
    let checked = tokio::task::spawn_blocking(move || open(&img_root, &open_path))
        .await
        .map_err(|_| ERR)??;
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
        a.art.serve(checked, &file, w, h, &fmt, r.ip).await?
    };
    // Only the current tag names this version. Browsers may keep it for a day.
    if tag_matches {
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
    let held = ImageKind::parse(label)
        .and_then(|kind| item.image_tag(kind))
        .map_or(subtle::Choice::from(0), |t| t.as_bytes().ct_eq(tag));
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
enum SortKey<'a> {
    None,
    Num(u64),
    Time(std::time::SystemTime),
    Date(chrono::NaiveDate),
    Str(&'a str),
}
fn cmp_sort_key(a: &SortKey<'_>, b: &SortKey<'_>) -> std::cmp::Ordering {
    use SortKey::*;
    match (a, b) {
        (Num(x), Num(y)) => x.cmp(y),
        (Num(_), None) => std::cmp::Ordering::Greater,
        (None, Num(_)) => std::cmp::Ordering::Less,
        (Time(x), Time(y)) => x.cmp(y),
        (Time(_), None) => std::cmp::Ordering::Greater,
        (None, Time(_)) => std::cmp::Ordering::Less,
        (Date(x), Date(y)) => x.cmp(y),
        (Date(_), None) => std::cmp::Ordering::Greater,
        (None, Date(_)) => std::cmp::Ordering::Less,
        (Str(x), Str(y)) => cmp_lowercase(x, y),
        (Str(x), None) => cmp_lowercase(x, ""),
        (None, Str(y)) => cmp_lowercase("", y),
        _ => std::cmp::Ordering::Equal,
    }
}
struct SubtitleUrl<'a>(&'a str, usize);
impl serde::Serialize for SubtitleUrl<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!(
            "/Videos/{}/{}/Subtitles/{}/Stream.vtt",
            self.0, self.0, self.1
        ))
    }
}
struct DirectStreamUrl<'a>(&'a str);
impl serde::Serialize for DirectStreamUrl<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("/Videos/{}/stream?Static=true", self.0))
    }
}
struct MediaStreamSerialize<'a> {
    stream: &'a MediaStream,
    index: usize,
    item_key: &'a str,
}
impl serde::Serialize for MediaStreamSerialize<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let s = self.stream;
        let extra = s.extra.as_deref();
        let is_external = extra.and_then(|e| e.is_external);
        let is_text_subtitle = extra.and_then(|e| e.is_text_subtitle);
        let supports_external = is_external == Some(true)
            || (is_external == Some(false) && is_text_subtitle == Some(true));
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("Type", s.kind.as_str())?;
        map.serialize_entry("Index", &self.index)?;
        map.serialize_entry("Codec", &*s.codec)?;
        map.serialize_entry("IsInterlaced", &false)?;
        map.serialize_entry(
            "IsDefault",
            &extra.and_then(|e| e.is_default).unwrap_or(false),
        )?;
        map.serialize_entry(
            "IsForced",
            &extra.and_then(|e| e.is_forced).unwrap_or(false),
        )?;
        map.serialize_entry("IsHearingImpaired", &false)?;
        map.serialize_entry("IsExternal", &is_external.unwrap_or(false))?;
        map.serialize_entry("IsTextSubtitleStream", &is_text_subtitle.unwrap_or(false))?;
        map.serialize_entry("SupportsExternalStream", &supports_external)?;
        if is_external != Some(true) {
            map.serialize_entry("Width", &s.width)?;
            map.serialize_entry("Height", &s.height)?;
            map.serialize_entry("Channels", &s.channels)?;
        }
        if let Some(e) = extra {
            if let Some(lang) = &e.language {
                map.serialize_entry("Language", &**lang)?;
            }
            if let Some(title) = &e.title {
                map.serialize_entry("Title", &**title)?;
            }
            if let Some(v) = e.is_commentary {
                map.serialize_entry("IsCommentary", &v)?;
            }
            if s.kind == StreamKind::Subtitle && e.is_external == Some(false) {
                map.serialize_entry("DisplayTitle", &SubtitleTitle(s))?;
            }
            if supports_external {
                map.serialize_entry("DeliveryMethod", "External")?;
                map.serialize_entry("DeliveryUrl", &SubtitleUrl(self.item_key, self.index))?;
            }
            if let Some(v) = &e.codec_tag {
                map.serialize_entry("CodecTag", &**v)?;
            }
            if let Some(v) = &e.video_range {
                map.serialize_entry("VideoRange", &**v)?;
            }
            if let Some(v) = &e.video_range_type {
                map.serialize_entry("VideoRangeType", &**v)?;
            }
            if let Some(v) = e.dv_profile {
                map.serialize_entry("DvProfile", &v)?;
            }
            if let Some(v) = e.dv_compat {
                map.serialize_entry("DvBlSignalCompatibilityId", &v)?;
            }
        }
        map.end()
    }
}
struct StreamsList<'a> {
    streams: &'a [MediaStream],
    item_key: &'a str,
}
impl serde::Serialize for StreamsList<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.streams.len()))?;
        for (index, stream) in self.streams.iter().enumerate() {
            seq.serialize_element(&MediaStreamSerialize {
                stream,
                index,
                item_key: self.item_key,
            })?;
        }
        seq.end()
    }
}
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct MediaSourceDto<'a> {
    id: &'a str,
    name: &'a str,
    #[serde(rename = "Type")]
    kind: &'static str,
    protocol: &'static str,
    container: &'a str,
    size: u64,
    bitrate: Option<u64>,
    run_time_ticks: u64,
    media_streams: StreamsList<'a>,
    supports_direct_play: bool,
    supports_direct_stream: bool,
    supports_transcoding: bool,
    supports_probing: bool,
    is_remote: bool,
    read_at_native_framerate: bool,
    ignore_dts: bool,
    ignore_index: bool,
    gen_pts_input: bool,
    is_infinite_stream: bool,
    requires_opening: bool,
    requires_closing: bool,
    requires_looping: bool,
    transcoding_sub_protocol: &'static str,
    has_segments: bool,
    default_audio_stream_index: Option<usize>,
    default_subtitle_stream_index: i32,
    direct_stream_url: DirectStreamUrl<'a>,
}
impl<'a> MediaSourceDto<'a> {
    fn new(item: &'a Item, media: &'a MediaInfo, default_audio: Option<usize>) -> Self {
        Self {
            id: &item.key,
            name: stem(&item.path),
            kind: "Default",
            protocol: "File",
            container: &media.container,
            size: media.size,
            bitrate: media.bitrate,
            run_time_ticks: media.runtime_ticks,
            media_streams: StreamsList {
                streams: &media.streams,
                item_key: &item.key,
            },
            supports_direct_play: true,
            supports_direct_stream: true,
            supports_transcoding: false,
            supports_probing: true,
            is_remote: false,
            read_at_native_framerate: false,
            ignore_dts: false,
            ignore_index: false,
            gen_pts_input: false,
            is_infinite_stream: false,
            requires_opening: false,
            requires_closing: false,
            requires_looping: false,
            transcoding_sub_protocol: "http",
            has_segments: false,
            default_audio_stream_index: default_audio,
            default_subtitle_stream_index: -1,
            direct_stream_url: DirectStreamUrl(&item.key),
        }
    }
}
struct GenreItemsSerialize<'a> {
    genres: &'a [SharedStr],
    genre_ids: Option<&'a Map<SharedStr, Box<str>>>,
}
impl serde::Serialize for GenreItemsSerialize<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        #[derive(Serialize)]
        struct Entry<'a> {
            #[serde(rename = "Name")]
            name: &'a str,
            #[serde(rename = "Id")]
            id: &'a str,
        }
        let mut seq = serializer.serialize_seq(Some(self.genres.len()))?;
        for g in self.genres {
            if let Some(id) = self.genre_ids.and_then(|m| m.get(g)) {
                seq.serialize_element(&Entry { name: g, id })?;
            } else {
                let h = hash(g);
                seq.serialize_element(&Entry {
                    name: g,
                    id: &h[..32],
                })?;
            }
        }
        seq.end()
    }
}
struct ImageTagsSerialize<'a>(&'a [(ImageKind, Box<str>)]);
impl serde::Serialize for ImageTagsSerialize<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (k, t) in self.0 {
            map.serialize_entry(k.as_str(), &**t)?;
        }
        map.end()
    }
}
struct BlurHashesSerialize<'a>(&'a [BlurHash]);
impl serde::Serialize for BlurHashesSerialize<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        struct Group<'a>(&'a [BlurHash], ImageKind);
        impl serde::Serialize for Group<'_> {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> std::result::Result<S::Ok, S::Error> {
                let mut map = serializer.serialize_map(None)?;
                for (k, tag, hash) in self.0 {
                    if *k == self.1 {
                        map.serialize_entry(&**tag, &**hash)?;
                    }
                }
                map.end()
            }
        }
        let mut map = serializer.serialize_map(None)?;
        for kind in [
            ImageKind::Primary,
            ImageKind::Backdrop,
            ImageKind::Logo,
            ImageKind::Thumb,
        ] {
            if self.0.iter().any(|(k, _, _)| *k == kind) {
                map.serialize_entry(kind.as_str(), &Group(self.0, kind))?;
            }
        }
        map.end()
    }
}
struct PremiereDateOut(chrono::NaiveDate);
impl serde::Serialize for PremiereDateOut {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!(
            "{:04}-{:02}-{:02}T00:00:00.0000000Z",
            self.0.year(),
            self.0.month(),
            self.0.day()
        ))
    }
}
struct DateCreatedOut(std::time::SystemTime);
impl serde::Serialize for DateCreatedOut {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use chrono::Timelike;
        let dt = chrono::DateTime::<chrono::Utc>::from(self.0);
        if (0..=9999).contains(&dt.year()) {
            serializer.collect_str(&format_args!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:09}Z",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second(),
                dt.nanosecond()
            ))
        } else {
            serializer.serialize_str(&dt.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true))
        }
    }
}
// Serialize an Item's JSON object with optional UserData directly from typed fields.
struct UserDataOut<'a> {
    key: &'a str,
    state: Option<auth::WatchState>,
}
impl<'a> UserDataOut<'a> {
    fn from_opt(key: &'a str, state: Option<auth::WatchState>) -> Self {
        Self { key, state }
    }
    fn from_ref(key: &'a str, state: Option<&auth::WatchState>) -> Self {
        Self {
            key,
            state: state.cloned(),
        }
    }
}
impl serde::Serialize for UserDataOut<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match &self.state {
            None => {
                let mut map = serializer.serialize_map(Some(6))?;
                map.serialize_entry("Played", &false)?;
                map.serialize_entry("PlaybackPositionTicks", &0u64)?;
                map.serialize_entry("IsFavorite", &false)?;
                map.serialize_entry("PlayCount", &0u32)?;
                map.serialize_entry("Key", self.key)?;
                map.serialize_entry("ItemId", self.key)?;
                map.end()
            }
            Some(s) => {
                let is_fixed = |k: &str| {
                    matches!(
                        k,
                        "Played"
                            | "PlaybackPositionTicks"
                            | "IsFavorite"
                            | "LastPlayedDate"
                            | "PlayCount"
                            | "Key"
                            | "ItemId"
                    )
                };
                let extra_count = s.extra.keys().filter(|k| !is_fixed(k)).count();
                let len = 6 + usize::from(s.last_played.is_some()) + extra_count;
                let mut map = serializer.serialize_map(Some(len))?;
                map.serialize_entry("Played", &s.played)?;
                map.serialize_entry("PlaybackPositionTicks", &s.position_ticks)?;
                map.serialize_entry("IsFavorite", &s.is_favorite)?;
                if let Some(date) = &s.last_played {
                    map.serialize_entry("LastPlayedDate", &**date)?;
                }
                for (k, v) in &s.extra {
                    if !is_fixed(k) {
                        map.serialize_entry(k, v)?;
                    }
                }
                map.serialize_entry("PlayCount", &u32::from(s.played))?;
                map.serialize_entry("Key", self.key)?;
                map.serialize_entry("ItemId", self.key)?;
                map.end()
            }
        }
    }
}
struct ItemSerialize<'a> {
    include_chapters: bool,
    include_item_id: bool,
    item: &'a Item,
    user_data: Option<UserDataOut<'a>>,
    genre_ids: Option<&'a Map<SharedStr, Box<str>>>,
}
impl serde::Serialize for ItemSerialize<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let it = self.item;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("PrimaryImageAspectRatio", &it.primary_aspect)?;
        map.serialize_entry("RunTimeTicks", &it.runtime_ticks())?;
        if let Some(media) = it.media.as_deref() {
            let default_audio = main_audio(&media.streams).next().map(|(i, _)| i);
            let src = MediaSourceDto::new(it, media, default_audio);
            map.serialize_entry("MediaSources", &[src])?;
            map.serialize_entry(
                "MediaStreams",
                &StreamsList {
                    streams: &media.streams,
                    item_key: &it.key,
                },
            )?;
        } else {
            map.serialize_entry("MediaSources", &[0u8; 0])?;
            map.serialize_entry("MediaStreams", &[0u8; 0])?;
        }
        map.serialize_entry(
            "GenreItems",
            &GenreItemsSerialize {
                genres: &it.genres,
                genre_ids: self.genre_ids,
            },
        )?;
        map.serialize_entry("Name", &*it.name)?;
        map.serialize_entry("Id", &it.key)?;
        if self.include_item_id {
            map.serialize_entry("ItemId", &it.key)?;
            map.serialize_entry("Artists", &[0u8; 0])?;
        }
        map.serialize_entry("ServerId", server_id())?;
        if !it.parent_id.is_empty() {
            map.serialize_entry("ParentId", &*it.parent_id)?;
        }
        map.serialize_entry("Type", it.kind())?;
        map.serialize_entry("IsFolder", &it.is_folder())?;
        map.serialize_entry("Overview", &*it.overview)?;
        map.serialize_entry("ProductionYear", &it.year)?;
        map.serialize_entry("PremiereDate", &it.premiere.map(PremiereDateOut))?;
        map.serialize_entry("Genres", &it.genres)?;
        map.serialize_entry("OfficialRating", &*it.official_rating)?;
        map.serialize_entry("DateCreated", &it.modified.map(DateCreatedOut))?;
        map.serialize_entry("ImageTags", &ImageTagsSerialize(&it.image_tags))?;
        if let Some(b) = it.image_tag(ImageKind::Backdrop) {
            map.serialize_entry("BackdropImageTags", &[b])?;
        } else {
            map.serialize_entry("BackdropImageTags", &[0u8; 0])?;
        }
        map.serialize_entry("LocationType", "FileSystem")?;
        map.serialize_entry("PlayAccess", "Full")?;
        if !it.blurhashes.is_empty() {
            map.serialize_entry("ImageBlurHashes", &BlurHashesSerialize(&it.blurhashes))?;
        }
        if let Some(ct) = it.collection {
            map.serialize_entry("CollectionType", ct.as_str())?;
        }
        if let Some(lib) = &it.library_id {
            map.serialize_entry("LibraryId", &**lib)?;
        }
        if let Some(sid) = &it.series_id {
            map.serialize_entry("SeriesId", &**sid)?;
        }
        if let Some(sn) = &it.series_name {
            map.serialize_entry("SeriesName", &**sn)?;
        }
        if let Some(season) = &it.season_id {
            map.serialize_entry("SeasonId", &**season)?;
        }
        if let Some((pid, tag)) = it.parent_backdrop.as_deref() {
            map.serialize_entry("ParentBackdropItemId", &**pid)?;
            map.serialize_entry("ParentBackdropImageTags", &[&**tag])?;
        }
        if let Some(media) = it.media.as_deref() {
            map.serialize_entry("MediaType", "Video")?;
            map.serialize_entry("VideoType", "VideoFile")?;
            map.serialize_entry("Container", &*media.container)?;
            if self.include_chapters && !media.chapters.is_empty() {
                struct ChaptersOut<'a>(&'a [Chapter]);
                impl serde::Serialize for ChaptersOut<'_> {
                    fn serialize<S: serde::Serializer>(
                        &self,
                        serializer: S,
                    ) -> std::result::Result<S::Ok, S::Error> {
                        use serde::ser::SerializeSeq;
                        #[derive(Serialize)]
                        #[serde(rename_all = "PascalCase")]
                        struct Row<'a> {
                            start_position_ticks: u64,
                            name: Option<&'a str>,
                            image_date_modified: &'static str,
                        }
                        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
                        for c in self.0 {
                            seq.serialize_element(&Row {
                                start_position_ticks: c.start_ticks,
                                name: c.name.as_deref(),
                                image_date_modified: "1970-01-01T00:00:00Z",
                            })?;
                        }
                        seq.end()
                    }
                }
                map.serialize_entry("Chapters", &ChaptersOut(&media.chapters))?;
            }
            map.serialize_entry("IndexNumber", &it.index_number)?;
            map.serialize_entry("ParentIndexNumber", &it.parent_index_number)?;
        } else if let Some(idx) = it.index_number {
            map.serialize_entry("IndexNumber", &idx)?;
        }
        if let Some(ud) = &self.user_data {
            map.serialize_entry("UserData", ud)?;
        }
        map.end()
    }
}
#[derive(Serialize)]
struct PageOut<'a> {
    #[serde(rename = "Items")]
    items: Vec<ItemSerialize<'a>>,
    #[serde(rename = "TotalRecordCount")]
    total: usize,
    #[serde(rename = "StartIndex")]
    start: usize,
}
// Stream large item pages targeting ~64 KiB chunks (plus at most one item) so
// concurrent full-library requests never allocate one multi-megabyte buffer.
const JSON_CHUNK: usize = 64 << 10;
struct PageStream {
    include_chapters: bool,
    catalog: Arc<Catalog>,
    indices: Vec<usize>,
    states: Vec<Option<auth::WatchState>>,
    total: usize,
    start: usize,
    pos: usize,
    done: bool,
}
impl futures_util::Stream for PageStream {
    type Item = std::io::Result<Bytes>;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        use std::io::Write;
        use std::task::Poll;
        let this = self.get_mut();
        if this.done {
            return Poll::Ready(None);
        }
        let mut buf = Vec::with_capacity(JSON_CHUNK + 4096);
        if this.pos == 0 {
            buf.extend_from_slice(b"{\"Items\":[");
        }
        while this.pos < this.indices.len() && buf.len() < JSON_CHUNK {
            if this.pos > 0 {
                buf.push(b',');
            }
            let it = &this.catalog[this.indices[this.pos]];
            let user_data = UserDataOut::from_opt(&it.key, this.states[this.pos].take());
            let out = ItemSerialize {
                include_chapters: this.include_chapters,
                include_item_id: false,
                item: it,
                user_data: Some(user_data),
                genre_ids: Some(&this.catalog.genre_ids),
            };
            if let Err(e) = serde_json::to_writer(&mut buf, &out) {
                this.done = true;
                return Poll::Ready(Some(Err(std::io::Error::other(e))));
            }
            this.pos += 1;
        }
        if this.pos >= this.indices.len() {
            let _ = write!(
                buf,
                "],\"TotalRecordCount\":{},\"StartIndex\":{}}}",
                this.total, this.start
            );
            this.done = true;
        }
        Poll::Ready(Some(Ok(Bytes::from(buf))))
    }
}
fn ok_json<T: Serialize>(v: &T) -> Result {
    Ok(Json(v).into_response())
}
fn watch_states(
    a: &App,
    uid: &str,
    watch_snapshot: Option<&Map<String, auth::WatchState>>,
    slice: &[&Item],
) -> Result<Vec<Option<auth::WatchState>>> {
    if let Some(w) = watch_snapshot {
        return Ok(slice.iter().map(|i| w.get(&i.key).cloned()).collect());
    }
    let db = a.db.lock().unwrap();
    let w = &db.users.get(uid).ok_or(NO)?.watch;
    Ok(slice.iter().map(|i| w.get(&i.key).cloned()).collect())
}
fn render_items<'a>(
    a: &App,
    uid: &str,
    watch_snapshot: Option<&Map<String, auth::WatchState>>,
    slice: &[&'a Item],
    include_chapters: bool,
    genre_ids: &'a Map<SharedStr, Box<str>>,
) -> Result<Vec<ItemSerialize<'a>>> {
    if slice.is_empty() {
        return Ok(vec![]);
    }
    let states = watch_states(a, uid, watch_snapshot, slice)?;
    Ok(slice
        .iter()
        .zip(states)
        .map(|(i, state)| ItemSerialize {
            include_chapters,
            include_item_id: false,
            item: i,
            user_data: Some(UserDataOut::from_opt(&i.key, state)),
            genre_ids: Some(genre_ids),
        })
        .collect())
}
pub async fn route(a: &App, r: &Call, p: &[&str], uid: &str) -> Result {
    if let ["Library", "RequestFile" | "RequestInventory", ..] = p {
        if r.method != "GET"
            || uid != ADMIN
            || r.public()
            || !r.ip.is_loopback()
            || !bool::from(
                hash(r.field("Token"))
                    .as_bytes()
                    .ct_eq(hash(&a.cfg.api_key).as_bytes()),
            )
        {
            return Err(DENY);
        }
        return match p {
            [_, "RequestFile", id] => request_file::lookup(a, id).await,
            [_, "RequestInventory", kind, id] if a.cfg.request_inventory => {
                inventory::lookup(a, kind, id)
            }
            _ => Err(MISS),
        };
    }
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
    if a.cfg.live_only() && live_access {
        const TV: &str = "fa2ce79aee73436da13e8974978ab61c";
        let folder = json!({"Id":TV,"ServerId":info()["Id"],"Name":"Live TV","Type":"CollectionFolder","CollectionType":"livetv","IsFolder":true});
        match p {
            ["Views"] | ["UserViews"] => {
                let start = r.num("startindex").unwrap_or(0);
                let items = if start == 0 && r.num("limit") != Some(0) {
                    vec![folder]
                } else {
                    vec![]
                };
                return ok(json!({"Items":items,"TotalRecordCount":1,"StartIndex":start}));
            }
            ["Items", TV] => return ok(folder),
            #[cfg(feature = "live-tv")]
            ["Items"]
                if r.get("parentid") == TV
                    || r.get("includeitemtypes").eq_ignore_ascii_case("TvChannel") =>
            {
                return live::route(a, r, &["LiveTv", "Channels"], uid).await;
            }
            _ => {}
        }
    }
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
            ["DisplayPreferences", id] => return ok(display_preferences(id, r.get("client"))),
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
    let allowed = |i: &Item| i.allowed(cap);
    let find = |k: &str| {
        all.at(k)
            .map(|i| &all[i])
            .filter(|i| allowed(i))
            .ok_or(MISS)
    };
    let unwatched = auth::WatchState::default();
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
            if item.is_folder() {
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
            let Some(file) = item.sub_path(idx) else {
                // An embedded text stream, served as WebVTT whatever the extension.
                let s = item
                    .media
                    .as_deref()
                    .and_then(|m| m.streams.get(idx))
                    .ok_or(MISS)?;
                if !s.is_embedded_text_subtitle() {
                    return Err(MISS);
                }
                let vtt = a.subs.vtt(item, idx).await?;
                return Ok(([("content-type", "text/vtt; charset=utf-8")], vtt).into_response());
            };
            let (sub_root, sub_file) = (item.root.clone(), file.clone());
            let mut text = tokio::task::spawn_blocking(move || text(&sub_root, &sub_file))
                .await
                .map_err(|_| ERR)??;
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
            let it = find(k)?;
            if it.is_folder() {
                return Err(BAD);
            }
            let Some(source) = negotiate(it, r) else {
                return Ok((
                    [("x-incompatible", "1")],
                    Json(json!({"ErrorCode":"NoCompatibleStream","MediaSources":[]})),
                )
                    .into_response());
            };
            #[derive(Serialize)]
            #[serde(rename_all = "PascalCase")]
            struct PlaybackOut<'a> {
                media_sources: [MediaSourceDto<'a>; 1],
                play_session_id: String,
            }
            return ok_json(&PlaybackOut {
                media_sources: [source],
                play_session_id: id(),
            });
        }
        ("POST", ["DisplayPreferences", _]) => return empty(),
        ("POST", ["Sessions", "Capabilities"] | ["Sessions", "Capabilities", "Full"]) => {
            return empty();
        }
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
            let runtime_ticks = item.runtime_ticks();
            let uid_owned = uid.to_owned();
            let k_owned = k.to_owned();
            let is_played_route = matches!(p[0], "PlayedItems" | "UserPlayedItems");
            let is_post = r.method == "POST";
            let is_delete = r.method == "DELETE";
            let update = move |db: &mut auth::Db| {
                let s = db
                    .users
                    .get_mut(&uid_owned)
                    .ok_or(NO)?
                    .watch
                    .entry(k_owned)
                    .or_default();
                if report {
                    if let Some(t) = pos {
                        s.position_ticks = t;
                        if runtime_ticks > 0 && t >= runtime_ticks - runtime_ticks / 10 {
                            s.played = true;
                            s.position_ticks = 0;
                        }
                    }
                } else if is_played_route {
                    s.played = is_post;
                    s.position_ticks = 0;
                } else {
                    s.is_favorite = is_post;
                }
                if report || is_played_route {
                    s.last_played = if is_delete {
                        None
                    } else {
                        Some(Arc::from(
                            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                        ))
                    };
                }
                Ok(s.clone())
            };
            let session_action = if report {
                let owner = hash(r.token());
                if p.last() == Some(&"Stopped") {
                    auth::SessionAction::Remove(owner)
                } else {
                    let mut session = r.session(uid, r.token());
                    session["PlayState"]["PositionTicks"] = json!(pos);
                    auth::SessionAction::Insert {
                        owner,
                        uid: uid.into(),
                        session,
                        item_key: item.key.clone(),
                    }
                }
            } else {
                auth::SessionAction::None
            };
            let force_persist = p != ["Sessions", "Playing", "Progress"];
            let state = auth::report_playback(a, force_persist, update, session_action).await?;
            if report {
                return empty();
            }
            return ok_json(&UserDataOut::from_opt(k, Some(state)));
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
    // Library rows group by default. The mixed Home hero opts in across libraries.
    let grouping = r.get("groupitems");
    let latest_group = latest
        && (grouping.eq_ignore_ascii_case("true")
            || (!parent.is_empty() && !grouping.eq_ignore_ascii_case("false")));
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
    // Parsed premiere date bound. A malformed non-empty bound yields Some(None) and matches nothing.
    let bound = |name: &str| {
        let v = r.get(name);
        (!v.is_empty()).then(|| {
            v.get(..10)
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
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
    let watch_snapshot: Option<Map<String, auth::WatchState>> =
        if needs_watch_filter || needs_date_played_sort {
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
        if slice.len() > 64 {
            let indices = slice.iter().map(|i| i.slot).collect::<Vec<_>>();
            let states = watch_states(a, uid, watch_snapshot.as_ref(), slice)?;
            let stream = PageStream {
                include_chapters,
                catalog: all.clone(),
                indices,
                states,
                total,
                start,
                pos: 0,
                done: false,
            };
            return Ok((
                [("content-type", "application/json")],
                Body::from_stream(stream),
            )
                .into_response());
        }
        ok_json(&PageOut {
            items: render_items(
                a,
                uid,
                watch_snapshot.as_ref(),
                slice,
                include_chapters,
                &all.genre_ids,
            )?,
            total,
            start,
        })
    };
    let named_str = |s: &str, set: &std::collections::HashSet<String>| {
        if s.is_ascii() && set.len() <= 8 {
            set.iter().any(|w| w.eq_ignore_ascii_case(s))
        } else {
            set.contains(&s.to_lowercase())
        }
    };
    // Latest checks types itself, as it may group episodes under their series.
    let typed = |i: &Item| latest || types_list.is_empty() || types_list.contains(&i.kind());
    // Query filters shared by every listing.
    let keep = |i: &Item| {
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
                i.genres
                    .iter()
                    .any(|g| all.genre_ids.get(g).is_some_and(|gid| gid.as_ref() == *id))
            })
        {
            return false;
        }
        if want_ratings
            .as_ref()
            .is_some_and(|set| !named_str(&i.official_rating, set))
            || want_genres
                .as_ref()
                .is_some_and(|set| !i.genres.iter().any(|g| named_str(g, set)))
            || want_years
                .as_ref()
                .is_some_and(|ys| !i.year.is_some_and(|y| ys.contains(&u64::from(y))))
        {
            return false;
        }
        if after.is_some() || before.is_some() {
            // PremiereDate is set whenever a year is known.
            let Some(date) = i.premiere else {
                return false;
            };
            if !after.is_none_or(|b| b.is_some_and(|b| date >= b))
                || !before.is_none_or(|b| b.is_some_and(|b| date <= b))
            {
                return false;
            }
        }
        if !series_id.is_empty() && i.series_id.as_deref() != Some(series_id) {
            return false;
        }
        if !season_id.is_empty() && i.season_id.as_deref() != Some(season_id) {
            return false;
        }
        if !item_id.is_empty() && i.key != item_id {
            return false;
        }
        if !media_types.is_empty()
            && !(i.media.is_some() && media_types.iter().any(|m| "Video".eq_ignore_ascii_case(m)))
        {
            return false;
        }
        if needs_watch_filter {
            let ud = watched(&i.key);
            if let Some(want) = is_played
                && ud.played != want
            {
                return false;
            }
            if let Some(want) = is_favorite
                && ud.is_favorite != want
            {
                return false;
            }
            if f_fav && !ud.is_favorite {
                return false;
            }
            if f_played && !ud.played {
                return false;
            }
            if f_unplayed && ud.played {
                return false;
            }
            if f_resumable && ud.position_ticks == 0 {
                return false;
            }
        }
        (parent.is_empty()
            || &*i.parent_id == parent
            || (deep
                && (i.library_id.as_deref() == Some(parent)
                    || i.series_id.as_deref() == Some(parent))))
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
        let scan_watch = |w: &Map<String, auth::WatchState>| {
            let mut st = std::collections::HashSet::<&str>::new();
            let mut pi = Map::<usize, Option<SharedStr>>::new();
            for (k, s) in w {
                if let Some(idx) = all.at(k) {
                    if let Some(sid) = all[idx].series_id.as_deref() {
                        st.insert(sid);
                    }
                    if s.played {
                        pi.insert(idx, s.last_played.clone());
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
            if !series_id.is_empty() && series.as_ref() != series_id {
                continue;
            }
            if started.contains(series.as_ref()) {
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
                buf.sort_by_key(|(_, e)| (e.parent_index_number, e.index_number));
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
                .min_by_key(|e| (e.parent_index_number, e.index_number))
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
        next.sort_by(|a, b| b.0.cmp(a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        let end = start.saturating_add(limit).min(total);
        let page_refs: Vec<&Item> = next[start..end].iter().map(|(_, e)| *e).collect();
        return page_out(&page_refs, total, start);
    }

    // Fast path for Movies/Recommendations: only inspect movies and similar movies.
    if p == ["Movies", "Recommendations"] {
        let limit = r.num("itemlimit").unwrap_or(8).clamp(1, 20);
        let (baseline, played_movies): (Option<&Item>, std::collections::HashSet<usize>) = {
            let scan_movies = |w: &Map<String, auth::WatchState>| {
                let mut best: Option<(SharedStr, &Item)> = None;
                let mut played = std::collections::HashSet::new();
                for (k, s) in w {
                    if let Some(idx) = all.at(k) {
                        let it = &all[idx];
                        if it.kind == Kind::Movie {
                            if s.played {
                                played.insert(idx);
                            }
                            if allowed(it)
                                && let Some(date) = &s.last_played
                                && best
                                    .as_ref()
                                    .is_none_or(|(d, _)| date.as_ref() >= d.as_ref())
                            {
                                best = Some((date.clone(), it));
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
                    i.kind == Kind::Movie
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
        let (name, id) = baseline.map_or(("", ""), |b| (&*b.name, b.key.as_str()));
        let category_id = hash(&format!("SimilarToRecentlyPlayed/{id}"));
        #[derive(Serialize)]
        struct RecOut<'a> {
            #[serde(rename = "BaselineItemName")]
            baseline_item_name: &'a str,
            #[serde(rename = "CategoryId")]
            category_id: &'a str,
            #[serde(rename = "RecommendationType")]
            recommendation_type: &'static str,
            #[serde(rename = "Items")]
            items: Vec<ItemSerialize<'a>>,
        }
        let items = render_items(
            a,
            uid,
            watch_snapshot.as_ref(),
            &picks,
            true,
            &all.genre_ids,
        )?;
        return ok_json(&[RecOut {
            baseline_item_name: name,
            category_id: &category_id[..32],
            recommendation_type: "SimilarToRecentlyPlayed",
            items,
        }]);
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
            let resumable = |w: &Map<String, auth::WatchState>| -> Vec<(Option<SharedStr>, usize)> {
                w.iter()
                    .filter(|(_, s)| s.position_ticks > 0)
                    .filter_map(|(k, s)| all.at(k).map(|i| (s.last_played.clone(), i)))
                    .collect()
            };
            let mut at = if let Some(ref w) = watch_snapshot {
                resumable(w)
            } else {
                let db = a.db.lock().unwrap();
                resumable(&db.users.get(uid).ok_or(NO)?.watch)
            };
            at.sort_unstable_by(|x, y| {
                y.0.as_deref()
                    .unwrap_or("")
                    .cmp(x.0.as_deref().unwrap_or(""))
                    .then(x.1.cmp(&y.1))
            });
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
        _ if !types_list.is_empty() => {
            let need_episodes = latest_group && types_list.contains(&"Series");
            if types_list.len() == 1 && !need_episodes {
                all.of_kind(types_list[0])
                    .iter()
                    .map(|&i| &all[i])
                    .collect()
            } else {
                let mut at: Vec<usize> = types_list
                    .iter()
                    .copied()
                    .chain(need_episodes.then_some("Episode"))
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
        // Serialize only the returned page directly without intermediate Value trees.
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
        let states = watch_states(a, uid, watch_snapshot.as_ref(), &item_refs)?;
        let mut item_iter = item_refs.into_iter().zip(states);
        #[derive(Serialize)]
        #[serde(untagged)]
        enum HintOut<'a> {
            Item(ItemSerialize<'a>),
            Channel(V),
        }
        #[derive(Serialize)]
        struct HintsOut<'a> {
            #[serde(rename = "SearchHints")]
            hints: Vec<HintOut<'a>>,
            #[serde(rename = "TotalRecordCount")]
            total: usize,
        }
        let hints = page_hits
            .into_iter()
            .map(|(_, _, hit)| match hit {
                Ok(_) => {
                    let (i, state) = item_iter.next().unwrap();
                    HintOut::Item(ItemSerialize {
                        include_chapters: true,
                        include_item_id: true,
                        item: i,
                        user_data: Some(UserDataOut::from_opt(&i.key, state)),
                        genre_ids: Some(&all.genre_ids),
                    })
                }
                Err(mut channel) => {
                    channel["ItemId"] = channel["Id"].clone();
                    channel["Artists"] = json!([]);
                    HintOut::Channel(channel)
                }
            })
            .collect::<Vec<_>>();
        return ok_json(&HintsOut { hints, total });
    }
    let items = ranked.into_iter().map(|(_, i)| i).collect::<Vec<_>>();
    if latest {
        let group = latest_group;
        let typed = |kind: &str| {
            types_list.is_empty()
                || types_list
                    .iter()
                    .any(|&t| t == kind || (group && kind == "Episode" && t == "Series"))
        };
        let mut leaves = items
            .into_iter()
            .filter(|i| !i.is_folder() && typed(i.kind()) && keep(i))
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
            let series = (group && leaf.kind == Kind::Episode)
                .then(|| all.at(leaf.series_id.as_deref()?))
                .flatten()
                .map(|n| &all[n])
                .filter(|s| allowed(s));
            // A missing or restricted series cannot stand in for a requested title.
            if series.is_none() && !types_list.is_empty() && !types_list.contains(&leaf.kind()) {
                continue;
            }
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
            &all.genre_ids,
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
                for g in &*i.genres {
                    set.insert(g);
                }
            }
            let mut out: Vec<&str> = set.into_iter().collect();
            out.sort_unstable();
            return page(out.into_iter().map(|g| name_entry(g, "Genre")).collect(), r);
        }
        ["Years"] => {
            let mut set = std::collections::HashSet::<u64>::new();
            for i in items.iter().filter(|i| keep(i)) {
                if let Some(y) = i.year {
                    set.insert(u64::from(y));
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
                for g in &*i.genres {
                    genre_set.insert(g);
                }
                if let Some(y) = i.year {
                    year_set.insert(u64::from(y));
                }
                if !i.official_rating.is_empty() {
                    rating_set.insert(&i.official_rating);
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
                .filter(|i| i.kind == Kind::CollectionFolder && keep(i))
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

    // Filter, sort, and slice purely on &Item references; serialize ONLY the final page slice.
    let mut list: Vec<&Item> = match p {
        ["Items"] => items
            .into_iter()
            .filter(|i| i.kind != Kind::CollectionFolder && keep(i))
            .collect(),
        ["Items" | "UserItems", "Resume"] => items.into_iter().filter(|i| keep(i)).collect(),
        ["Shows", k, ty] => {
            let kind = ty.trim_end_matches('s');
            items
                .into_iter()
                .filter(|i| i.kind() == kind && i.series_id.as_deref() == Some(*k) && keep(i))
                .collect()
        }
        ["Items", k, "Similar"] => {
            let limit = r.num("limit").unwrap_or(12).min(50);
            let mut matched: Vec<&Item> = items
                .into_iter()
                .filter(|i| keep(i))
                .take(limit + 1)
                .collect();
            let lead = matched.iter().position(|i| i.key == *k).ok_or(MISS)?;
            let item = matched.remove(lead);
            // The item keeps its place in its set only beside another visible movie of that set.
            let in_set =
                item.set.is_some() && (matched.iter()).any(|i| i.key != *k && i.set == item.set);
            matched.retain(|i| i.kind == item.kind && (i.key != *k || in_set));
            matched.truncate(limit);
            matched
        }
        ["Items", k] => {
            let found = items
                .into_iter()
                .find(|i| i.key == *k && keep(i))
                .ok_or(MISS)?;
            return ok_json(
                &render_items(
                    a,
                    uid,
                    watch_snapshot.as_ref(),
                    &[found],
                    true,
                    &all.genre_ids,
                )?[0],
            );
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
        // Keep at most 4 distinct primary sort keys; apply least-significant first.
        let mut fields: Vec<String> = Vec::new();
        for f in sortby.split(',').filter(|f| !f.is_empty()) {
            let key = f.to_ascii_lowercase();
            if !fields.contains(&key) {
                fields.push(key);
                if fields.len() == 4 {
                    break;
                }
            }
        }
        fields.reverse();
        let last_pass = fields.len().saturating_sub(1);
        for (pass, field) in fields.iter().enumerate() {
            if field == "random" {
                let seed = r.get("seed");
                if !seed.is_empty() {
                    let base = fnv1a_bytes(fnv1a_bytes(FNV_OFFSET, seed.as_bytes()), b"|");
                    let mut keyed: Vec<(u64, &str, &Item)> = list
                        .iter()
                        .map(|&item| {
                            let id = item.key.as_str();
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
                    list.shuffle(&mut rand::rng());
                }
                continue;
            }
            // Newest first unless asked otherwise, for Recently Added.
            let descending = if field == "datecreated" { !asc } else { desc };
            // Extract each item's sort key once (O(N) lookups instead of O(N log N)),
            // keeping the prior position for exact stable tie-breaking.
            let mut keyed: Vec<(usize, SortKey<'_>, &Item)> = list
                .iter()
                .enumerate()
                .map(|(idx, &item)| {
                    let key = match field.as_str() {
                        "sortname" | "name" => SortKey::Str(&item.name),
                        "datecreated" => item.modified.map_or(SortKey::None, SortKey::Time),
                        "dateplayed" => watched(&item.key)
                            .last_played
                            .as_deref()
                            .map_or(SortKey::None, SortKey::Str),
                        "productionyear" => item
                            .year
                            .map_or(SortKey::None, |y| SortKey::Num(u64::from(y))),
                        "premieredate" => item.premiere.map_or(SortKey::None, SortKey::Date),
                        "indexnumber" => item
                            .index_number
                            .map_or(SortKey::None, |n| SortKey::Num(u64::from(n))),
                        "parentindexnumber" => item
                            .parent_index_number
                            .map_or(SortKey::None, |n| SortKey::Num(u64::from(n))),
                        "runtimeticks" => SortKey::Num(item.runtime_ticks()),
                        "officialrating" => SortKey::Str(&item.official_rating),
                        "overview" => SortKey::Str(&item.overview),
                        "id" => SortKey::Str(&item.key),
                        "serverid" => SortKey::Str(server_id()),
                        "parentbackdropitemid" => item
                            .parent_backdrop
                            .as_deref()
                            .map_or(SortKey::None, |(id, _)| SortKey::Str(id)),
                        "parentid" => SortKey::Str(&item.parent_id),
                        "libraryid" => item
                            .library_id
                            .as_deref()
                            .map_or(SortKey::None, SortKey::Str),
                        "seriesid" => item
                            .series_id
                            .as_deref()
                            .map_or(SortKey::None, SortKey::Str),
                        "seriesname" => item
                            .series_name
                            .as_deref()
                            .map_or(SortKey::None, SortKey::Str),
                        "seasonid" => item
                            .season_id
                            .as_deref()
                            .map_or(SortKey::None, SortKey::Str),
                        "container" => item
                            .media
                            .as_deref()
                            .map_or(SortKey::None, |m| SortKey::Str(&m.container)),
                        "mediatype" => item
                            .media
                            .as_ref()
                            .map_or(SortKey::None, |_| SortKey::Str("Video")),
                        "videotype" => item
                            .media
                            .as_ref()
                            .map_or(SortKey::None, |_| SortKey::Str("VideoFile")),
                        "collectiontype" => item
                            .collection
                            .map_or(SortKey::None, |c| SortKey::Str(c.as_str())),
                        "locationtype" => SortKey::Str("FileSystem"),
                        "playaccess" => SortKey::Str("Full"),
                        "type" => SortKey::Str(item.kind()),
                        _ => SortKey::None,
                    };
                    (idx, key, item)
                })
                .collect();
            let cmp = |a: &(usize, SortKey<'_>, &Item), b: &(usize, SortKey<'_>, &Item)| {
                let ord = cmp_sort_key(&a.1, &b.1);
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
    pub(crate) fn set_name(&mut self, name: String) {
        self.name = name.into_boxed_str();
    }
    pub(crate) fn set_test_media(&mut self, container: &str, streams: &[V]) {
        if let Some(m) = self.media.as_deref_mut() {
            m.container = SharedStr::from(container);
            m.streams = streams.iter().filter_map(MediaStream::from_value).collect();
        }
    }
    pub(crate) fn from_synthetic(
        root: &Path,
        path: &Path,
        key: String,
        data: V,
        images: Map<String, PathBuf>,
        rating_score: u32,
        modified_secs: u64,
    ) -> Self {
        Self::try_from_v1(V1Item {
            genre_hint: None,
            path: path.to_path_buf(),
            root: root.to_path_buf(),
            key,
            data,
            images,
            subs: Map::new(),
            rating: Rating::Known(rating_score),
            modified: Some(std::time::UNIX_EPOCH + Duration::from_secs(modified_secs)),
        })
        .unwrap()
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
        self.serve(file, path, w, h, fmt, IpAddr::V4(Ipv4Addr::LOCALHOST))
            .await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn year_only_release_sorts_between_dated_movies() {
        let dated = |year| chrono::NaiveDate::from_ymd_opt(year, 5, 1);
        let middle = release_date(None, Some(2002));
        assert!(release_date(dated(2001), None) < middle);
        assert!(middle < release_date(dated(2003), Some(2000)));
    }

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
        fn text(v: &Option<Box<str>>) -> &str {
            v.as_deref().unwrap_or_default()
        }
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
            assert_eq!(text(&nfo.title), "First Half / Second Half");
            assert_eq!(text(&nfo.season), "13");
            assert_eq!(text(&nfo.episode), "1");
            assert_eq!(text(&nfo.aired), "2022-11-11");
            assert_eq!(text(&nfo.plot), "Plot 1.");
            assert_eq!(text(&nfo.mpaa), "TV-Y7");
            assert_eq!(&*nfo.genres, [Box::<str>::from("Animation")]);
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
            assert_eq!(text(&nfo.mpaa), want, "{first} {second}");
        }
        let scores = "<episodedetails><ratingscore>7</ratingscore></episodedetails>\
                      <episodedetails><ratingscore>14</ratingscore></episodedetails>";
        assert_eq!(text(&parse_nfo(scores, 0, (0, 0)).ratingscore), "14");
        // One document parses as before. Invalid XML yields no fields.
        let single = format!("{decl}{}", episode(1, "", "TV-G"));
        let nfo = parse_nfo(&single, 0, (0, 0));
        assert_eq!(text(&nfo.title), "");
        assert!(nfo.title.is_some());
        assert_eq!(text(&nfo.mpaa), "TV-G");
        for invalid in [
            "not xml",
            "<episodedetails><title>A</title>",
            "<episodedetails/>trailing",
            "<episodedetails><title>A</title></episodedetails>text<episodedetails/>",
            "<?xml version=\"1.0\"?><!DOCTYPE x><episodedetails/><episodedetails/>",
        ] {
            assert!(parse_nfo(invalid, 0, (0, 0)).fields_empty(), "{invalid}");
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
