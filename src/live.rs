use super::*;
use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::{Client, Url};
use std::{
    collections::{HashSet, VecDeque},
    io::{BufRead, Read},
    sync::Weak,
};
use tokio::sync::{Notify, watch};
mod logo;
mod pump;
mod transport;
const UP: Code = Code::BAD_GATEWAY;
const DEAD: Code = Code::GATEWAY_TIMEOUT;
// One whole playlist or guide download. A large guide streams for minutes.
const CATALOG: Duration = Duration::from_secs(300);
// Longest wait for the next body chunk.
const CATALOG_STALL: Duration = Duration::from_secs(30);
// Body chunks queued between the download and the parser.
const CHUNKS: usize = 8;
// Bodies stream to the parser and are never held whole. These caps bound
// decoded bytes, and gzipped bytes on the wire.
const PLAYLIST_MAX: u64 = 128 << 20;
const GUIDE_MAX: u64 = 1 << 30;
const WIRE_MAX: u64 = 512 << 20;
// One XML event (tag, text or CDATA) may not use more bytes than this.
const EVENT_MAX: usize = 1 << 20;
// How long a tune-in waits for a slot that is being released. Never longer
// than a quarter of the lease idle time.
const ZAP: Duration = Duration::from_secs(1);
// Leases one device may hold at once: enough for picture-in-picture, never
// every household slot.
const PER_OWNER: usize = 2;
// Sharp feeds can stay silent for five seconds before their first frame.
const BETTER_START: u32 = 2;
#[derive(Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub(super) playlists: Vec<String>,
    guides: Vec<String>,
    mapping: Map<String, String>,
    user_agent: String,
    slots: Option<usize>,
    pub(super) playlist_slots: Vec<usize>,
    deadline_ms: u64,
    idle_ms: u64,
    // Let media streams follow an HTTPS-to-HTTP redirect. Playlists and guides never do.
    allow_http_stream_redirects: bool,
}
impl Config {
    // Only media streams may opt in. Playlist and guide fetches never downgrade.
    fn downgrade(&self, stream: bool) -> bool {
        stream && self.allow_http_stream_redirects
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            playlists: vec![],
            guides: vec![],
            mapping: Map::new(),
            user_agent: "Corrosion".into(),
            slots: None,
            playlist_slots: vec![],
            deadline_ms: 5000,
            idle_ms: 18000,
            allow_http_stream_redirects: false,
        }
    }
}
#[derive(Clone)]
struct Channel {
    playlist: usize,
    url: Url,
    guide: String,
    number: u32,
    // `tvg-logo` from the playlist.
    tvg_logo: Option<Url>,
    // The playlist logo, else the guide icon, with its image tag.
    logo: Option<(Url, String)>,
    data: V,
    // Folded name, built once per refresh.
    search: crate::search::Entry,
}
struct Program {
    guide: Arc<str>,
    title: Arc<str>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}
// A guide entry stored compactly and serialized directly on request.
struct Listing {
    id: [u8; 16],
    channel: Arc<str>,
    title: Arc<str>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}
fn parse_listing_id(s: &str) -> Option<[u8; 16]> {
    (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| uuid::Uuid::parse_str(s).ok().map(uuid::Uuid::into_bytes))?
}
impl serde::Serialize for Listing {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(6))?;
        let mut id_buf = uuid::Uuid::encode_buffer();
        let id = uuid::Uuid::from_bytes(self.id)
            .simple()
            .encode_lower(&mut id_buf);
        map.serialize_entry("Id", id)?;
        map.serialize_entry("Type", "Program")?;
        map.serialize_entry("ChannelId", &*self.channel)?;
        map.serialize_entry("Name", &*self.title)?;
        map.serialize_entry("StartDate", &self.start.to_rfc3339())?;
        map.serialize_entry("EndDate", &self.end.to_rfc3339())?;
        map.end()
    }
}
#[derive(Default)]
struct Catalog {
    channels: Map<String, Channel>,
    guides: Vec<Vec<Program>>,
    // Per guide: wanted guide ID to its `<channel>` icon.
    icons: Vec<Map<String, Url>>,
    status: Vec<bool>,
    listings: Arc<Vec<Listing>>,
}
#[derive(Clone)]
struct Provider {
    http: Client,
    catalog: Client,
    deadline: Duration,
    // Wait for the first keyframe. Longer for a better picture: another stream plays meanwhile.
    start: Duration,
}
// Follow at most five redirects, only to HTTP(S), and from HTTPS to HTTP only
// when `downgrade` is set. Providers often send streams to an edge host.
// reqwest keeps the User-Agent and drops credential headers when the host changes.
fn hop_allowed(from: Option<&Url>, to: &Url, downgrade: bool) -> bool {
    match (from.map(Url::scheme), to.scheme()) {
        (Some("https"), "http") => downgrade,
        (_, scheme) => matches!(scheme, "http" | "https"),
    }
}
fn redirects(downgrade: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |hop| {
        if hop.previous().len() > 5 {
            hop.error("too many redirects")
        } else if hop_allowed(hop.previous().last(), hop.url(), downgrade) {
            hop.follow()
        } else {
            hop.stop()
        }
    })
}
impl Provider {
    async fn send(
        &self,
        req: reqwest::RequestBuilder,
        wait: Duration,
    ) -> Result<reqwest::Response> {
        let res = tokio::time::timeout(wait, req.send())
            .await
            .map_err(|_| DEAD)?
            .map_err(|e| if e.is_timeout() { DEAD } else { UP })?;
        if !res.status().is_success()
            || res.headers().get("content-type").is_some_and(|x| {
                x.to_str()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains("html")
            })
        {
            return Err(UP);
        }
        Ok(res)
    }
    async fn open(&self, url: Url) -> Result<reqwest::Response> {
        self.send(self.http.get(url), self.deadline).await
    }
    async fn bytes(&self, mut res: reqwest::Response, max: usize) -> Result<Vec<u8>> {
        tokio::time::timeout(self.deadline, async {
            let mut v = vec![];
            while let Some(chunk) = res.chunk().await.map_err(|_| UP)? {
                if v.len() + chunk.len() > max {
                    return Err(UP);
                }
                v.extend(chunk)
            }
            Ok(v)
        })
        .await
        .map_err(|_| DEAD)?
    }
    // Stream a playlist or guide body into `parse` on a blocking thread.
    // Ask for gzip and decode by magic bytes, so `Content-Encoding: gzip` and
    // `.gz` files both work. Never ask for gzip on video streams.
    async fn stream<T: Send + 'static>(
        &self,
        url: &str,
        max: u64,
        parse: impl FnOnce(Box<dyn BufRead + Send>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let url = Url::parse(url).map_err(|_| UP)?;
        let total = CATALOG.max(self.deadline);
        let stall = CATALOG_STALL.max(self.deadline);
        let until = tokio::time::Instant::now() + total;
        let req = self.catalog.get(url).header("accept-encoding", "gzip");
        let mut res = self.send(req, total).await?;
        let (tx, rx) = tokio::sync::mpsc::channel(CHUNKS);
        // Dropping `tx` without the end marker fails the parse, so a stall,
        // a timeout or a cut connection never reads as a short document.
        tokio::spawn(tokio::time::timeout_at(until, async move {
            while let Ok(Ok(next)) = tokio::time::timeout(stall, res.chunk()).await {
                let end = next.is_none();
                if tx.send(next).await.is_err() || end {
                    break;
                }
            }
        }));
        let body = Chunks {
            rx,
            cur: Bytes::new(),
            done: false,
        };
        tokio::task::spawn_blocking(move || parse(decode(body, max).map_err(|_| UP)?))
            .await
            .unwrap_or(Err(UP))
    }
}
// Blocking reader over the download's chunks. `None` marks a complete body.
struct Chunks {
    rx: tokio::sync::mpsc::Receiver<Option<Bytes>>,
    cur: Bytes,
    done: bool,
}
impl Read for Chunks {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.cur.is_empty() && !self.done {
            match self.rx.blocking_recv() {
                Some(Some(b)) => self.cur = b,
                Some(None) => self.done = true,
                None => return Err(std::io::Error::other("download failed")),
            }
        }
        let n = self.cur.len().min(out.len());
        out[..n].copy_from_slice(&self.cur[..n]);
        self.cur = self.cur.slice(n..);
        Ok(n)
    }
}
// Fail a body with more than `left` bytes instead of cutting it short.
struct Bounded<R> {
    inner: R,
    left: u64,
}
impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let room = out
            .len()
            .min(usize::try_from(self.left + 1).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut out[..room])?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| std::io::Error::other("body too large"))?;
        Ok(n)
    }
}
// Sniff the gzip magic bytes on the stream and decode all gzip members.
fn decode(mut r: impl Read + Send + 'static, max: u64) -> std::io::Result<Box<dyn BufRead + Send>> {
    let mut head = [0; 2];
    let mut n = 0;
    while n < 2 {
        match r.read(&mut head[n..])? {
            0 => break,
            k => n += k,
        }
    }
    let r = std::io::Cursor::new(head).take(n as u64).chain(r);
    Ok(if head[..n] == [0x1f, 0x8b] {
        let wire = Bounded {
            inner: r,
            left: WIRE_MAX.min(max),
        };
        Box::new(std::io::BufReader::new(Bounded {
            inner: flate2::read::MultiGzDecoder::new(wire),
            left: max,
        }))
    } else {
        Box::new(std::io::BufReader::new(Bounded {
            inner: r,
            left: max,
        }))
    })
}
fn label(s: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() || s.contains("//") || s.len() > 512 {
        return Err(UP);
    }
    Ok(s.into())
}
// Browsing never tunes a channel. Attach codecs after validating the selected program.
fn source(k: &str, lease: Option<&str>, streams: &[V]) -> V {
    let mut data = json!({
        "Id": k, "Type":"Default","RunTimeTicks":0,"Protocol":"Http","Container":"ts",
        "IsRemote":false,"ReadAtNativeFramerate":false,"IgnoreDts":false,"IgnoreIndex":false,
        "GenPtsInput":false,"RequiresLooping":false,"SupportsProbing":true,
        "TranscodingSubProtocol":"http","HasSegments":false,
        "IsInfiniteStream":true,"SupportsDirectStream":true,"SupportsDirectPlay":true,
        "SupportsTranscoding":false,"RequiresOpening":lease.is_none(),"RequiresClosing":lease.is_some(),
        "OpenToken":lease.map_or_else(||format!("channel.{k}"),|key|format!("lease.{key}")),
        "MediaStreams":streams,
        "DefaultAudioStreamIndex":streams.iter().find(|s|s["Type"]=="Audio").map(|s|&s["Index"])
    });
    if let Some(lease) = lease {
        data["LiveStreamId"] = json!(lease);
        data["DirectStreamUrl"] = json!(format!("/Videos/{k}/stream?LiveStreamId={lease}"));
        data["Path"] = json!(format!("/Videos/{k}/live.m3u8?LiveStreamId={lease}"));
        data["TranscodingUrl"] = data["Path"].clone();
        data["TranscodingSubProtocol"] = json!("hls");
    }
    data
}
// Split `#EXTINF:` attributes from the title at the first comma outside quotes.
fn extinf(line: &str) -> Option<(&str, &str)> {
    let body = line.strip_prefix("#EXTINF:")?;
    let mut quoted = false;
    for (i, c) in body.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => return Some((&body[..i], &body[i + 1..])),
            _ => {}
        }
    }
    None
}
// Add the playlist's channels to `out`. Skip a bad entry, never the whole
// playlist. A playlist with no usable entry fails.
fn playlist(text: impl BufRead, out: &mut Map<String, Channel>, index: usize) -> Result<()> {
    let before = out.len();
    let (mut header, mut meta) = (false, None);
    for line in text.lines() {
        let line = line.map_err(|_| UP)?;
        let line = line.trim_start_matches('\u{feff}').trim();
        if !header {
            if line.is_empty() {
                continue;
            }
            if !line.starts_with("#EXTM3U") {
                return Err(UP);
            }
            header = true;
        }
        if line.starts_with("#EXTINF:") {
            meta = extinf(line).map(|(a, t)| (a.to_owned(), t.to_owned()));
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((attrs, title)) = meta.take() else {
            continue;
        };
        let attrs = attrs.as_str();
        let Ok(name) = label(&title) else { continue };
        let Some(url) = Url::parse(line)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
        else {
            continue;
        };
        let attr = |key: &str| {
            attrs
                .split_once(&format!("{key}=\""))
                .and_then(|(_, v)| v.split_once('"'))
                .map(|x| x.0.trim())
                .filter(|v| !v.is_empty())
        };
        let guide = attr("tvg-id").unwrap_or(&name).to_owned();
        // The first channel keeps the plain guide key. Variants that share a
        // guide ID, such as HD and SD, get their own key.
        let k = [guide.clone(), format!("{guide}\n{name}")]
            .into_iter()
            .chain((2..).map(|n| format!("{guide}\n{name}\n{n}")))
            .map(|s| {
                (if index == 0 {
                    hash(&s)
                } else {
                    hash(&format!("playlist:{index}\0{s}"))
                })[..32]
                    .to_string()
            })
            .find(|k| !out.contains_key(k))
            .unwrap();
        let number = attr("tvg-chno")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(out.len() as u32 + 1);
        // The playlist's `group-title` becomes the channel's one tag; the Web UI groups by it.
        let group = attr("group-title").and_then(|g| label(g).ok());
        let data = json!({
            "Id": k, "Name": name,"Type": "TvChannel","ServerId":super::info()["Id"],
            "MediaSources":[source(&k,None,&[])], "MediaStreams":[], "ImageTags":{},
            "UserData":{"Played":false,"IsFavorite":false,"PlaybackPositionTicks":0,"PlayCount":0,"Key":k,"ItemId":k},
            "PrimaryImageAspectRatio":1.777778,"RunTimeTicks":0,
            "ChannelType": "TV", "MediaType": "Video",
            "Number": number.to_string(), "IsFolder": false,
            "Tags": group.into_iter().collect::<Vec<_>>()
        });
        let search = crate::search::Entry::new(&data);
        out.insert(
            k.clone(),
            Channel {
                playlist: index,
                url,
                guide,
                number,
                tvg_logo: attr("tvg-logo").and_then(logo::parse),
                logo: None,
                data,
                search,
            },
        );
    }
    if out.len() == before {
        return Err(UP);
    }
    Ok(())
}
// XMLTV time: `YYYYMMDDhhmm[ss] [+zzzz]`. A missing zone means UTC.
fn xmltv_time(s: &str) -> Option<DateTime<Utc>> {
    let (digits, zone) = s.trim().split_once(' ').unwrap_or((s.trim(), ""));
    if !matches!(digits.len(), 12 | 14) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = format!("{digits:0<14}");
    match zone.trim() {
        "" => NaiveDateTime::parse_from_str(&digits, "%Y%m%d%H%M%S")
            .ok()
            .map(|t| t.and_utc()),
        zone => DateTime::parse_from_str(&format!("{digits} {zone}"), "%Y%m%d%H%M%S %z")
            .ok()
            .map(|t| t.to_utc()),
    }
}
// Fail any XML event larger than EVENT_MAX. `fill_buf` never exposes more than
// the room left, so one event never copies more. Reset `used` after each event.
struct Capped<R> {
    inner: R,
    used: usize,
}
impl<R: BufRead> Read for Capped<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = {
            let b = self.fill_buf()?;
            let n = b.len().min(out.len());
            out[..n].copy_from_slice(&b[..n]);
            n
        };
        self.consume(n);
        Ok(n)
    }
}
impl<R: BufRead> BufRead for Capped<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.used > EVENT_MAX {
            return Err(std::io::Error::other("XML event too large"));
        }
        let room = EVENT_MAX + 1 - self.used;
        let b = self.inner.fill_buf()?;
        Ok(&b[..b.len().min(room)])
    }
    fn consume(&mut self, n: usize) {
        self.used += n;
        self.inner.consume(n)
    }
}
// Stream the XMLTV document. Keep only programmes for wanted guide IDs, and
// skip a malformed programme. A broken document fails. A valid one may hold no
// wanted programme; the caller decides. The parser does not read external DTDs
// or expand custom entities.
//
// A programme's channel matches a wanted ID exactly, else without case, else
// through a `<display-name>` of its `<channel>`. Per wanted ID only the best
// kind of match is kept, so an exact ID always wins.
// A `<channel>` icon is kept for the wanted ID its channel matches, by the
// same ranks; the first icon of the best match wins.
fn guide(src: impl BufRead, wanted: &HashSet<String>) -> Result<(Vec<Program>, Map<String, Url>)> {
    use quick_xml::events::{BytesStart, Event};
    struct Draft {
        rank: u8,
        guide: Arc<str>,
        start: Option<DateTime<Utc>>,
        end: Option<DateTime<Utc>>,
        title: Option<String>,
    }
    let attr = |e: &BytesStart, k: &str| -> Option<String> {
        Some(
            e.try_get_attribute(k)
                .ok()??
                .unescape_value()
                .ok()?
                .into_owned(),
        )
    };
    let wanted_arc: Map<&str, Arc<str>> = wanted
        .iter()
        .map(|w| (w.as_str(), Arc::<str>::from(w.as_str())))
        .collect();
    // Lowercase ID to wanted ID; `None` when two wanted IDs differ only in case.
    let mut folded: Map<String, Option<Arc<str>>> = Map::new();
    for w in wanted_arc.values() {
        folded
            .entry(w.to_lowercase())
            .and_modify(|v| *v = None)
            .or_insert_with(|| Some(w.clone()));
    }
    let find = |id: &str| -> Option<(u8, Arc<str>)> {
        match wanted_arc.get(id) {
            Some(w) => Some((0, w.clone())),
            None => Some((1, folded.get(&id.to_lowercase())?.as_ref()?.clone())),
        }
    };
    // Channel ID to the wanted ID it is named after; `None` when ambiguous.
    let mut alias: Map<String, Option<Arc<str>>> = Map::new();
    let mut claimed: Map<Arc<str>, String> = Map::new();
    // Collect at most one byte past the label limit, so `label` rejects it.
    let append = |s: &mut String, v: &str| {
        for c in v.chars() {
            if s.len() > 512 {
                break;
            }
            s.push(c)
        }
    };
    let mut xml = quick_xml::Reader::from_reader(Capped {
        inner: src,
        used: 0,
    });
    let mut buf = vec![];
    let (mut depth, mut root) = (0, false);
    let mut current: Option<Draft> = None;
    // A `<channel>` ID that no wanted ID matches directly.
    let mut channel: Option<String> = None;
    // The current `<channel>` ID and its first valid icon.
    let mut icon_channel: Option<String> = None;
    let mut icon: Option<Url> = None;
    let mut icons = vec![];
    let mut text: Option<String> = None;
    let mut out = vec![];
    loop {
        let event = xml.read_event_into(&mut buf).map_err(|_| UP)?;
        xml.get_mut().used = 0;
        match event {
            Event::Start(e) => {
                depth += 1;
                match (depth, e.name().as_ref()) {
                    (1, b"tv") => root = true,
                    (1, _) => return Err(UP),
                    (2, b"programme") => {
                        current = attr(&e, "channel")
                            .and_then(|c| label(&c).ok())
                            .and_then(|c| find(&c).or_else(|| Some((2, alias.get(&c)?.clone()?))))
                            .map(|(rank, guide)| Draft {
                                rank,
                                guide,
                                start: attr(&e, "start").as_deref().and_then(xmltv_time),
                                end: attr(&e, "stop").as_deref().and_then(xmltv_time),
                                title: None,
                            })
                    }
                    (2, b"channel") => {
                        icon_channel = attr(&e, "id").and_then(|c| label(&c).ok());
                        channel = icon_channel.clone().filter(|c| find(c).is_none())
                    }
                    (3, b"icon") if icon_channel.is_some() && icon.is_none() => {
                        icon = attr(&e, "src").and_then(|s| logo::parse(&s))
                    }
                    (3, b"title") if current.as_ref().is_some_and(|d| d.title.is_none()) => {
                        text = Some(String::new())
                    }
                    (3, b"display-name") if channel.is_some() => text = Some(String::new()),
                    _ => {}
                }
            }
            Event::Empty(e) => match (depth, e.name().as_ref()) {
                (0, b"tv") => root = true,
                (0, _) => return Err(UP),
                (2, b"icon") if icon_channel.is_some() && icon.is_none() => {
                    icon = attr(&e, "src").and_then(|s| logo::parse(&s))
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(s) = &mut text {
                    match t.unescape() {
                        Ok(v) => append(s, &v),
                        // An unknown entity spoils only this programme or name.
                        Err(_) => (current, text) = (None, None),
                    }
                }
            }
            Event::CData(t) => {
                if let Some(s) = &mut text {
                    append(s, &String::from_utf8_lossy(&t))
                }
            }
            Event::End(_) => {
                if depth == 3
                    && let Some(s) = text.take()
                {
                    if let Some(d) = &mut current {
                        d.title = Some(s)
                    } else if let Some(c) = &channel
                        && !alias.contains_key(c)
                        && let Some((_, w)) = label(&s).ok().and_then(|n| find(&n))
                    {
                        // Two channels named after one wanted ID match neither.
                        match claimed.get(&w) {
                            Some(other) => {
                                alias.insert(other.clone(), None);
                                alias.insert(c.clone(), None);
                            }
                            None => {
                                claimed.insert(w.clone(), c.clone());
                                alias.insert(c.clone(), Some(w));
                            }
                        }
                    }
                }
                if depth == 2 {
                    channel = None;
                    // Keep icons only for channels that match a wanted ID.
                    if let (Some(c), Some(u)) = (icon_channel.take(), icon.take())
                        && (find(&c).is_some() || alias.contains_key(&c))
                    {
                        icons.push((c, u))
                    }
                    if let Some(d) = current.take()
                        && let (Some(start), Some(end), Some(title)) = (d.start, d.end, d.title)
                        && let Ok(title) = label(&title)
                        && start < end
                    {
                        out.push((
                            d.rank,
                            Program {
                                guide: d.guide,
                                title: Arc::from(title),
                                start,
                                end,
                            },
                        ))
                    }
                }
                depth -= 1;
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !root || depth != 0 {
        return Err(UP);
    }
    let mut best: Map<Arc<str>, u8> = Map::new();
    for (rank, p) in &out {
        let b = best.entry(p.guide.clone()).or_insert(*rank);
        *b = (*b).min(*rank);
    }
    let mut out: Vec<Program> = out
        .into_iter()
        .filter(|(rank, p)| best[&p.guide] == *rank)
        .map(|(_, p)| p)
        .collect();
    out.shrink_to_fit();
    // An alias may have turned ambiguous after its channel closed.
    let mut found: Map<Arc<str>, (u8, Url)> = Map::new();
    for (c, u) in icons {
        let Some((rank, w)) = find(&c).or_else(|| Some((2, alias.get(&c)?.clone()?))) else {
            continue;
        };
        if found.get(&w).is_none_or(|(r, _)| rank < *r) {
            found.insert(w, (rank, u));
        }
    }
    Ok((
        out,
        found
            .into_iter()
            .map(|(w, (_, u))| (w.to_string(), u))
            .collect(),
    ))
}
// Index non-overlapping programmes once per guide ID, in source priority order.
fn listings(cat: &Catalog, mapping: &Map<String, String>) -> Vec<Listing> {
    let mut schedule: Map<&str, std::collections::BTreeMap<DateTime<Utc>, &Program>> = Map::new();
    for p in cat.guides.iter().flatten() {
        let times = schedule.entry(p.guide.as_ref()).or_default();
        if times
            .range(..p.end)
            .next_back()
            .is_none_or(|(_, q)| q.end <= p.start)
        {
            times.insert(p.start, p);
        }
    }
    let mut v = vec![];
    for (id, ch) in &cat.channels {
        let guide = mapping.get(&ch.guide).unwrap_or(&ch.guide);
        let Some(selected) = schedule.get(guide.as_str()) else {
            continue;
        };
        let channel: Arc<str> = Arc::from(id.as_str());
        for p in selected.values() {
            let start = p.start.to_rfc3339();
            let mut hasher = Sha256::new();
            hasher.update(id.as_bytes());
            hasher.update(start.as_bytes());
            let digest = hasher.finalize();
            let mut lid = [0u8; 16];
            lid.copy_from_slice(&digest[..16]);
            v.push(Listing {
                id: lid,
                channel: channel.clone(),
                title: p.title.clone(),
                start: p.start,
                end: p.end,
            })
        }
    }
    v.sort_by_key(|l| l.start);
    v.shrink_to_fit();
    v
}
// The playlist logo wins; else the first guide, in source order, with an icon.
// The tag names the final URL, so a changed logo gets a new tag.
fn logos(cat: &mut Catalog, mapping: &Map<String, String>, tag_key: &str) {
    for ch in cat.channels.values_mut() {
        let guide = mapping.get(&ch.guide).unwrap_or(&ch.guide);
        let url =
            (ch.tvg_logo.clone()).or_else(|| cat.icons.iter().find_map(|m| m.get(guide)).cloned());
        ch.logo = url.map(|u| {
            let tag = keyed_tag(tag_key, u.as_str());
            (u, tag)
        });
        ch.data["ImageTags"] = match &ch.logo {
            Some((_, tag)) => json!({ "Primary": tag }),
            None => json!({}),
        };
    }
}
// Refresh again soon after a failure, then back off. Success waits four hours.
pub fn retry_after(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 => 4 * 3600,
        1 => 60,
        2 => 120,
        3 => 300,
        4 => 900,
        5 => 1800,
        _ => 3600,
    })
}
// Upstream connections: the limit and the number in use. The admin can change
// the limit at run time. A lower limit never ends a stream; it only blocks new
// tunes until enough streams end.
#[derive(Default)]
struct Slots {
    count: Mutex<Counts>,
    freed: Notify,
}
#[derive(Default)]
struct Counts {
    limit: usize,
    used: usize,
    playlists: Vec<(usize, usize)>,
}
struct Slot(Arc<Slots>, usize);
impl Drop for Slot {
    fn drop(&mut self) {
        let mut c = self.0.count.lock().unwrap();
        c.used -= 1;
        c.playlists[self.1].1 -= 1;
        drop(c);
        self.0.freed.notify_waiters();
    }
}
impl Slots {
    fn try_take(self: &Arc<Self>, index: usize) -> Option<Slot> {
        let mut c = self.count.lock().unwrap();
        let (limit, used) = c.playlists[index];
        if (c.limit != 0 && c.used >= c.limit) || (limit != 0 && used >= limit) {
            return None;
        }
        c.used += 1;
        c.playlists[index].1 += 1;
        Some(Slot(self.clone(), index))
    }
    fn set(&self, limit: usize) {
        self.count.lock().unwrap().limit = limit;
        self.freed.notify_waiters();
    }
    fn usage(&self) -> (usize, usize) {
        let c = self.count.lock().unwrap();
        (c.limit, c.used)
    }
}
pub struct Live {
    cfg: Config,
    tag_key: String,
    provider: Provider,
    logos: logo::Logos,
    cat: RwLock<Catalog>,
    slots: Arc<Slots>,
    hubs: Mutex<Map<String, Weak<Hub>>>,
    leases: Arc<Mutex<Map<String, Lease>>>,
    refresh_lock: tokio::sync::Mutex<()>,
}
#[derive(Clone)]
struct Segment {
    start: DateTime<Utc>,
    discontinuity: bool,
    seq: u64,
    data: Bytes,
    duration: f64,
}
#[derive(Default, Clone)]
struct Ring {
    // Shared media position at a monotonic instant, independent of lease start times.
    playout: Option<(Instant, DateTime<Utc>)>,
    streams: Vec<V>,
    target: Option<u64>,
    skipped_discontinuities: u64,
    segments: VecDeque<Segment>,
    retained: VecDeque<Segment>,
    error: Option<Code>,
    // Where the tuner offers a sharper feed of this channel.
    better: Option<Url>,
}
impl Ring {
    fn position(&self, now: Instant) -> Option<DateTime<Utc>> {
        let (at, date) = self.playout?;
        Some(date + now.duration_since(at))
    }

    fn update_playout(&mut self, now: Instant, end: DateTime<Utc>) {
        // Aim just over two segments back. Keep the same running clock through
        // jitter, but re-anchor after stalls, initial bursts or cadence changes.
        let unit = self
            .segments
            .iter()
            .rev()
            .take(6)
            .map(|s| s.duration)
            .fold(1.0, f64::max);
        if let Some(pos) = self.position(now) {
            let lead = (end - pos).num_milliseconds() as f64 / 1000.;
            if (1.6 * unit..=2.9 * unit).contains(&lead) && pos >= self.segments[0].start {
                return;
            }
        }
        self.playout = Some((now, end - Duration::from_secs_f64(2.3 * unit)));
    }
}
struct Hub {
    rx: watch::Receiver<Ring>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Hub {
    fn drop(&mut self) {
        self.task.abort()
    }
}
struct Lease {
    owner: String,
    play_session: Option<String>,
    session: V,
    channel: String,
    uid: String,
    hub: Arc<Hub>,
    last: Instant,
    direct: bool,
    // A direct viewer has taken every segment and waits for the next.
    waiting: bool,
    closed: watch::Sender<bool>,
}
impl Lease {
    fn available(&self, cfg: &Config) -> bool {
        !self.direct && self.last.elapsed() < Duration::from_millis(cfg.idle_ms)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.closed.send_replace(true);
    }
}
// Make room for one more lease of `owner`: drop its least recently used
// leases until it holds fewer than PER_OWNER.
fn make_room(leases: &mut Map<String, Lease>, owner: &str) {
    loop {
        let mine = leases.iter().filter(|(_, l)| l.owner == owner);
        if mine.clone().count() < PER_OWNER {
            break;
        }
        let oldest = mine.min_by_key(|(_, l)| l.last).map(|(id, _)| id.clone());
        leases.remove(&oldest.unwrap());
    }
}
// How a stream opens. `Beside` runs next to the device's current lease and never ends a stream,
// so it needs room that is already there. It carries the sharper feed, or none for the channel's own.
enum Open {
    Tune,
    Beside(Option<Url>),
}
fn has_room(leases: &Map<String, Lease>, owner: &str) -> bool {
    leases.values().filter(|l| l.owner == owner).count() < PER_OWNER
}
// A direct-TS response. It holds no ring between polls, so a client that
// stops reading pins no segments, and the reaper frees its slot.
struct Direct {
    leases: Arc<Mutex<Map<String, Lease>>>,
    key: String,
    closed: watch::Receiver<bool>,
    hub: Weak<Hub>,
    seq: u64,
    last_touch: Instant,
    last_waiting: bool,
    touch_interval: Duration,
}
impl Direct {
    // Record that the client still reads. Throttled so steady streaming never
    // contends on the global lease mutex; state transitions flush immediately.
    // False when the lease is gone.
    fn touch(&mut self, waiting: bool) -> bool {
        if *self.closed.borrow() {
            return false;
        }
        if waiting == self.last_waiting && self.last_touch.elapsed() < self.touch_interval {
            return true;
        }
        let mut leases = self.leases.lock().unwrap();
        let Some(l) = leases.get_mut(&self.key) else {
            return false;
        };
        let now = Instant::now();
        l.last = now;
        l.waiting = waiting;
        self.last_touch = now;
        self.last_waiting = waiting;
        true
    }
}
impl Drop for Direct {
    fn drop(&mut self) {
        self.leases.lock().unwrap().remove(&self.key);
    }
}
impl Live {
    pub fn new(cfg: &Config, live_only: bool, tag_key: String) -> Self {
        assert!(
            cfg.deadline_ms > 0 && cfg.idle_ms >= 2,
            "invalid tuner deadlines"
        );
        let deadline = Duration::from_millis(cfg.deadline_ms);
        // Keep-alive lets HLS reuse connections for playlist and segment polls.
        let http = Client::builder()
            .user_agent(&cfg.user_agent)
            .connect_timeout(deadline)
            .read_timeout(deadline)
            .redirect(redirects(cfg.downgrade(true)))
            .build()
            .unwrap_or_else(|_| panic!("bad tuner configuration"));
        let catalog = Client::builder()
            .user_agent(&cfg.user_agent)
            .connect_timeout(deadline)
            .read_timeout(CATALOG_STALL.max(deadline))
            .redirect(redirects(cfg.downgrade(false)))
            .build()
            .unwrap_or_else(|_| panic!("bad tuner configuration"));
        Self {
            cfg: cfg.clone(),
            tag_key,
            provider: Provider {
                http,
                catalog,
                deadline,
                start: deadline,
            },
            logos: logo::Logos::new(cfg),
            cat: Default::default(),
            slots: Arc::new(Slots {
                count: Mutex::new(Counts {
                    limit: cfg.slots.unwrap_or(usize::from(!live_only)),
                    used: 0,
                    playlists: (0..cfg.playlists.len())
                        .map(|i| (cfg.playlist_slots.get(i).copied().unwrap_or(0), 0))
                        .collect(),
                }),
                ..Default::default()
            }),
            hubs: Default::default(),
            leases: Default::default(),
            refresh_lock: Default::default(),
        }
    }
    // Channels whose names match, as search hints.
    pub fn search(&self, q: &crate::search::Query) -> Vec<(u32, V)> {
        let cat = self.cat.read().unwrap();
        let mut hits = cat
            .channels
            .values()
            .filter_map(|c| {
                let score = crate::search::score(&c.search, q)?;
                let mut x = c.data.clone();
                x["ChannelId"] = x["Id"].clone();
                Some((score, x))
            })
            .collect::<Vec<_>>();
        hits.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1["Name"].as_str().cmp(&b.1["Name"].as_str()))
        });
        hits
    }
    // New tunes use the new limit at once. Streams in progress continue.
    pub fn set_slots(&self, limit: usize) {
        self.slots.set(limit)
    }
    pub async fn refresh(&self) -> Result<()> {
        let _guard = self.refresh_lock.lock().await;
        let mut channels = Map::new();
        let mut valid = true;
        for (index, url) in self.cfg.playlists.iter().enumerate() {
            let parse = move |r| {
                let mut found = Map::new();
                playlist(r, &mut found, index)?;
                Ok(found)
            };
            match self.provider.stream(url, PLAYLIST_MAX, parse).await {
                Ok(found) => channels.extend(found),
                Err(_) => {
                    valid = false;
                    let cat = self.cat.read().unwrap();
                    channels.extend(
                        cat.channels
                            .iter()
                            .filter(|(_, c)| c.playlist == index)
                            .map(|(k, c)| (k.clone(), c.clone())),
                    );
                }
            }
        }
        if !channels.is_empty() {
            // Keep logos from the stored guides while new guides download.
            let mut cat = self.cat.write().unwrap();
            cat.channels = channels;
            logos(&mut cat, &self.cfg.mapping, &self.tag_key);
        }
        // Keep only programmes for mapped channels, so large guides stay small.
        let wanted: Arc<HashSet<String>> = Arc::new({
            let cat = self.cat.read().unwrap();
            cat.channels
                .values()
                .map(|c| self.cfg.mapping.get(&c.guide).unwrap_or(&c.guide).clone())
                .collect()
        });
        for (i, url) in self.cfg.guides.iter().enumerate() {
            // No catalog lock is held while the guide downloads and parses.
            let w = wanted.clone();
            let parsed = self
                .provider
                .stream(url, GUIDE_MAX, move |r| guide(r, &w))
                .await;
            let mut cat = self.cat.write().unwrap();
            if cat.guides.len() <= i {
                cat.guides.push(vec![]);
                cat.icons.push(Map::new());
                cat.status.push(false)
            }
            // A valid guide with no programme for our channels is healthy,
            // unless it would wipe programmes we still show.
            let parsed = parsed.and_then(|(g, icons)| {
                let wipes = g.is_empty()
                    && cat.guides[i]
                        .iter()
                        .any(|p| wanted.contains(p.guide.as_ref()));
                if wipes { Err(UP) } else { Ok((g, icons)) }
            });
            cat.status[i] = parsed.is_ok();
            if let Ok((g, icons)) = parsed {
                cat.guides[i] = g;
                cat.icons[i] = icons
            } else {
                valid = false
            }
        }
        let built = Arc::new(listings(&self.cat.read().unwrap(), &self.cfg.mapping));
        let old = {
            let mut cat = self.cat.write().unwrap();
            let old = std::mem::replace(&mut cat.listings, built);
            logos(&mut cat, &self.cfg.mapping, &self.tag_key);
            old
        };
        drop(old);
        if valid { Ok(()) } else { Err(UP) }
    }
    #[cfg(test)]
    pub(crate) fn slot_limit(&self) -> usize {
        self.slots.usage().0
    }
    #[cfg(test)]
    pub(crate) fn stored_programmes(&self) -> usize {
        self.cat.read().unwrap().guides.iter().map(Vec::len).sum()
    }
    // Publish the hub in the same critical section as admission. Two simultaneous
    // viewers of the last available channel must both be able to join it.
    fn try_hub(&self, k: &str, url: &Url, index: usize, better: bool) -> Option<Arc<Hub>> {
        let mut hubs = self.hubs.lock().unwrap();
        if let Some(hub) = hubs.get(k).and_then(Weak::upgrade) {
            return Some(hub);
        }
        let permit = self.slots.try_take(index)?;
        hubs.retain(|_, h| h.strong_count() > 0);
        let url = url.clone();
        let (tx, rx) = watch::channel(Ring::default());
        let mut provider = self.provider.clone();
        if better {
            provider.start *= BETTER_START;
        }
        let viewers = Arc::downgrade(&self.leases);
        let stream = rx.clone();
        let task = tokio::spawn(async move {
            let _permit = permit;
            pump::run(provider, url, tx).await;
            // End every viewer of this failed pump, never a replacement hub.
            if let Some(viewers) = viewers.upgrade() {
                viewers
                    .lock()
                    .unwrap()
                    .retain(|_, l| !l.hub.rx.same_channel(&stream));
            }
        });
        let hub = Arc::new(Hub { task, rx });
        hubs.insert(k.into(), Arc::downgrade(&hub));
        self.slots.freed.notify_waiters();
        Some(hub)
    }
    async fn join(
        &self,
        a: &App,
        r: &Call,
        k: &str,
        user: &str,
        play_session: Option<&str>,
        open: Open,
    ) -> Result<String> {
        let (evict, better) = match open {
            Open::Tune => (true, None),
            Open::Beside(url) => (false, url),
        };
        let owner = hash(r.token());
        // The better picture runs beside the channel's own stream, on its own hub.
        let name = if better.is_some() {
            format!("{k}+better")
        } else {
            k.to_owned()
        };
        // An unknown channel never evicts a working stream.
        let (url, index) = {
            let cat = self.cat.read().unwrap();
            let channel = cat.channels.get(k).ok_or(MISS)?;
            (
                better.as_ref().unwrap_or(&channel.url).clone(),
                channel.playlist,
            )
        };
        let bounded = self.slots.usage().0 != 0 && self.cfg.playlist_slots.is_empty();
        let is_api_key = owner == hash(&a.cfg.api_key);
        if !evict && !has_room(&self.leases.lock().unwrap(), &owner) {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        let open_hub = || self.try_hub(&name, &url, index, better.is_some());
        let hub = if let Some(hub) = open_hub() {
            hub
        } else {
            if !evict {
                return Err(Code::TOO_MANY_REQUESTS);
            }
            // Legacy global limits let a channel change free this device's slot.
            // Source-specific limits must never evict a different source.
            if bounded {
                self.leases
                    .lock()
                    .unwrap()
                    .retain(|_, l| l.owner != owner || l.channel == k);
            }
            let wait = ZAP.min(Duration::from_millis(self.cfg.idle_ms) / 4);
            tokio::time::timeout(wait, async {
                loop {
                    let changed = self.slots.freed.notified();
                    tokio::pin!(changed);
                    changed.as_mut().enable();
                    if let Some(hub) = open_hub() {
                        break hub;
                    }
                    changed.await;
                }
            })
            .await
            .map_err(|_| Code::TOO_MANY_REQUESTS)?
        };
        let mut rx = hub.rx.clone();
        tokio::time::timeout(self.provider.deadline * 3, async {
            loop {
                {
                    let ring = rx.borrow_and_update();
                    if let Some(e) = ring.error {
                        return Err(e);
                    }
                    if !ring.segments.is_empty() {
                        return Ok(());
                    }
                }
                rx.changed().await.map_err(|_| UP)?;
            }
        })
        .await
        .map_err(|_| DEAD)??;
        // Serialize final validation and publication with device revocation.
        let mut db = a.db.lock().unwrap();
        if db.identify(a, r).as_deref() != Some(user) {
            return Err(NO);
        }
        if !db.users.get(user).is_some_and(auth::User::live_access) {
            return Err(DENY);
        }
        let key = id();
        let mut active = self.leases.lock().unwrap();
        if let Some(e) = hub.rx.borrow().error {
            return Err(e);
        }
        // Concurrent tunes may all have passed the first check.
        // User sessions always stay within PER_OWNER leases, even with per-playlist
        // or unlimited tuner limits. Loopback API automation may span playlists when unbounded.
        if (bounded || !is_api_key) && evict {
            make_room(&mut active, &owner);
        } else if !evict && !has_room(&active, &owner) {
            return Err(Code::TOO_MANY_REQUESTS);
        }
        let (closed, mut ended) = watch::channel(false);
        active.insert(
            key.clone(),
            Lease {
                owner,
                play_session: play_session.map(str::to_owned),
                session: r.session(user, r.token()),
                hub,
                channel: k.into(),
                uid: user.into(),
                last: Instant::now(),
                direct: false,
                waiting: false,
                closed,
            },
        );
        drop(active);
        let leases = self.leases.clone();
        let token = key.clone();
        let idle = Duration::from_millis(self.cfg.idle_ms);
        // Reap a lease nobody polls. A direct viewer counts as idle only when
        // it stops taking segments that are ready; a caught-up one never is.
        // An evicted or closed lease ends this task at once.
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(idle / 2) => {}
                    _ = ended.changed() => break,
                }
                let mut map = leases.lock().unwrap();
                let Some(l) = map.get(&token) else { break };
                if !(l.direct && l.waiting) && l.last.elapsed() >= idle {
                    map.remove(&token);
                    break;
                }
            }
        });
        Ok(key)
    }
    pub fn retain_users(&self, valid: impl Fn(&str) -> bool) {
        self.leases.lock().unwrap().retain(|_, l| valid(&l.uid));
    }
    pub fn retain_sessions(&self, valid: impl Fn(&str) -> bool) {
        self.leases.lock().unwrap().retain(|_, l| valid(&l.owner));
    }
    pub fn close_all(&self) {
        self.leases.lock().unwrap().clear();
    }
    pub fn sessions(&self) -> Vec<V> {
        let cat = self.cat.read().unwrap();
        self.leases
            .lock()
            .unwrap()
            .values()
            .filter_map(|lease| {
                let channel = cat.channels.get(&lease.channel)?;
                let mut session = lease.session.clone();
                let mut item = channel.data.clone();
                let streams = lease.hub.rx.borrow().streams.clone();
                item["MediaStreams"] = json!(streams);
                item["MediaSources"][0] = source(&lease.channel, None, &streams);
                session["NowPlayingItem"] = item;
                Some(session)
            })
            .collect()
    }
    // Native players may drop credentials on subrequests. The random lease ID
    // grants read access only to this channel's HLS output while its session lives.
    pub fn native_hls(&self, a: &App, r: &Call, p: &[&str]) -> Result {
        let key = r.get("livestreamid");
        let db = a.db.lock().unwrap();
        let owner = {
            let leases = self.leases.lock().unwrap();
            let lease = leases
                .get(key)
                .filter(|l| l.available(&self.cfg))
                .ok_or(NO)?;
            if db.session_user(a, &lease.owner) != Some(lease.uid.as_str()) {
                return Err(NO);
            }
            if !db.users.get(&lease.uid).is_some_and(|u| u.live_access()) {
                return Err(DENY);
            }
            lease.owner.clone()
        };
        match p {
            [
                "Videos",
                k,
                kind @ ("live.m3u8" | "master.m3u8" | "main.m3u8"),
            ] => self.serve(k, key.into(), &owner, kind, r),
            ["Videos", k, "segments", file] => self.segment(&owner, k, key, file),
            _ => Err(NO),
        }
    }
    fn opened(&self, owner: &str, key: &str) -> Result<V> {
        let mut leases = self.leases.lock().unwrap();
        let lease = leases
            .get_mut(key)
            .filter(|l| l.owner == owner && l.available(&self.cfg))
            .ok_or(NO)?;
        lease.last = Instant::now();
        Ok(source(
            &lease.channel,
            Some(key),
            &lease.hub.rx.borrow().streams,
        ))
    }
    // The sharper feed the tuner offers beside this lease's stream, and its name.
    async fn better(&self, owner: &str, key: &str) -> Result<Option<(String, Url, String)>> {
        let (channel, url) = {
            let leases = self.leases.lock().unwrap();
            let lease = leases
                .get(key)
                .filter(|l| l.owner == owner && l.available(&self.cfg))
                .ok_or(NO)?;
            let url = lease.hub.rx.borrow().better.clone();
            (lease.channel.clone(), url)
        };
        let Some(url) = url else { return Ok(None) };
        let ask = self.provider.http.head(url.clone());
        let Ok(res) = self.provider.send(ask, self.provider.deadline).await else {
            return Ok(None);
        };
        let name = res.headers().get("x-quality").and_then(|v| v.to_str().ok());
        Ok(name
            .and_then(|n| label(n).ok())
            .filter(|n| n.len() <= 16)
            .map(|n| (channel, url, n)))
    }
    fn segment(&self, owner: &str, k: &str, key: &str, file: &str) -> Result {
        let n = file
            .strip_suffix(".ts")
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or(MISS)?;
        let mut leases = self.leases.lock().unwrap();
        let lease = leases
            .get_mut(key)
            .filter(|l| l.owner == owner && l.channel == k && l.available(&self.cfg))
            .ok_or(MISS)?;
        let ring = lease.hub.rx.borrow();
        let s = ring
            .segments
            .iter()
            .chain(ring.retained.iter())
            .find(|s| s.seq == n)
            .ok_or(MISS)?;
        lease.last = Instant::now();
        Ok(([("content-type", "video/mp2t")], s.data.clone()).into_response())
    }
    fn serve(&self, k: &str, key: String, owner: &str, kind: &str, r: &Call) -> Result {
        let now = Instant::now();
        if kind.ends_with(".m3u8") {
            let sync = r.get("livesync") == "1";
            let rx = {
                let mut leases = self.leases.lock().unwrap();
                let lease = leases
                    .get_mut(&key)
                    .filter(|l| l.owner == owner && l.channel == k && l.available(&self.cfg))
                    .ok_or(MISS)?;
                if !sync || r.method != "HEAD" {
                    lease.last = now;
                }
                lease.hub.rx.clone()
            };
            let ring = rx.borrow();
            let duration = ring.target.ok_or(UP)?;
            let skipped = ring.skipped_discontinuities;
            let segments = &ring.segments;
            use std::fmt::Write;
            let mut text = String::with_capacity(160 + segments.len() * (64 + k.len() + key.len()));
            let _ = write!(
                text,
                "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-TARGETDURATION:{duration}\n#EXT-X-DISCONTINUITY-SEQUENCE:{skipped}\n#EXT-X-MEDIA-SEQUENCE:{}\n",
                segments[0].seq
            );
            for s in segments {
                if s.discontinuity {
                    text.push_str("#EXT-X-DISCONTINUITY\n");
                }
                if sync {
                    let date = s.start.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    let _ = writeln!(text, "#EXT-X-PROGRAM-DATE-TIME:{date}");
                }
                let _ = writeln!(
                    text,
                    "#EXTINF:{:.3},\n/Videos/{k}/segments/{}.ts?LiveStreamId={key}",
                    s.duration, s.seq
                );
            }
            let mut response =
                ([("content-type", "application/vnd.apple.mpegurl")], text).into_response();
            if sync {
                let headers = response.headers_mut();
                headers.insert(
                    "cache-control",
                    axum::http::HeaderValue::from_static("no-store"),
                );
                if let Some(pos) = ring.position(Instant::now())
                    && pos >= segments[0].start
                    && pos < segments.back().unwrap().start
                {
                    headers.insert("x-corrosion-playout-ms", pos.timestamp_millis().into());
                }
            }
            return Ok(response);
        }
        let direct = {
            let mut leases = self.leases.lock().unwrap();
            let lease = leases
                .get_mut(&key)
                .filter(|l| l.owner == owner && l.channel == k && l.available(&self.cfg))
                .ok_or(MISS)?;
            lease.last = now;
            lease.direct = true;
            let seq = lease.hub.rx.borrow().segments.back().unwrap().seq;
            Direct {
                leases: self.leases.clone(),
                key,
                closed: lease.closed.subscribe(),
                hub: Arc::downgrade(&lease.hub),
                seq,
                last_touch: now,
                last_waiting: false,
                touch_interval: Duration::from_secs(1)
                    .min(Duration::from_millis(self.cfg.idle_ms) / 4),
            }
        };
        let stream = futures_util::stream::unfold(direct, |mut d| async move {
            loop {
                if *d.closed.borrow() {
                    return None;
                }
                let mut rx = d.hub.upgrade()?.rx.clone();
                let next = rx
                    .borrow_and_update()
                    .segments
                    .iter()
                    .find(|s| s.seq >= d.seq)
                    .cloned();
                if !d.touch(next.is_none()) {
                    return None;
                }
                if let Some(s) = next {
                    d.seq = s.seq + 1;
                    return Some((Ok::<_, std::convert::Infallible>(s.data), d));
                }
                tokio::select! {_ = d.closed.changed()=>return None,res=rx.changed()=>if res.is_err(){return None}}
            }
        });
        Ok(([("content-type", "video/mp2t")], Body::from_stream(stream)).into_response())
    }
}
pub fn handles(a: &App, p: &[&str]) -> bool {
    match p {
        ["LiveTv" | "LiveStreams", ..]
        | ["DisplayPreferences", "livetv"]
        | ["Videos", "ActiveEncodings"] => true,
        ["Items" | "Videos", k, ..] => a.live.cat.read().unwrap().channels.contains_key(*k),
        _ => false,
    }
}
// Serve the logo of channel `k`. Without a token, the caller must name the
// current tag, which only a Live TV listing hands out; else 401.
pub async fn logo(a: &App, r: &Call, k: &str, anonymous: bool) -> Result {
    let l = &a.live;
    let found = l
        .cat
        .read()
        .unwrap()
        .channels
        .get(k)
        .map(|c| c.logo.clone());
    let held = |tag: &str| {
        let want = r.get("tag").as_bytes();
        !want.is_empty() && bool::from(subtle::ConstantTimeEq::ct_eq(tag.as_bytes(), want))
    };
    let (url, tag) = match found.flatten() {
        Some((_, tag)) if anonymous && !held(&tag) => return Err(NO),
        Some(logo) => logo,
        None if anonymous => return Err(NO),
        None => return Err(MISS),
    };
    let mut res = l.logos.serve(&a.art, url, &tag, r).await?;
    // Only the current tag names this logo. Anything else is never stored.
    if held(&tag) {
        res.headers_mut().insert(
            "cache-control",
            axum::http::HeaderValue::from_static("private, max-age=86400, immutable"),
        );
    }
    Ok(res)
}
pub async fn route(a: &App, r: &Call, p: &[&str], uid: &str) -> Result {
    let l = &a.live;
    let owner = hash(r.token());
    let key = [
        r.get("livestreamid"),
        r.get("playsessionid"),
        r.body["LiveStreamId"]
            .as_str()
            .or_else(|| r.body["liveStreamId"].as_str())
            .unwrap_or(""),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or("");
    match (r.method.as_str(), p) {
        ("GET", ["LiveTv", "Channels"]) => {
            let cat = l.cat.read().unwrap();
            let mut channels: Vec<&Channel> = cat.channels.values().collect();
            let total = channels.len();
            let start = r.num("startindex").unwrap_or(0);
            let limit = r.num("limit").unwrap_or(total);
            if limit == 0 || start >= total {
                return ok(json!({"Items": [], "TotalRecordCount": total, "StartIndex": start}));
            }
            channels.sort_by_key(|c| (c.number, c.playlist));
            let end = start.saturating_add(limit).min(total);
            let items: Vec<V> = channels[start..end]
                .iter()
                .map(|c| c.data.clone())
                .collect();
            ok(json!({"Items": items, "TotalRecordCount": total, "StartIndex": start}))
        }
        ("GET", ["LiveTv", "Channels", k] | ["Items", k]) => ok(l
            .cat
            .read()
            .unwrap()
            .channels
            .get(*k)
            .ok_or(MISS)?
            .data
            .clone()),
        ("GET" | "POST", ["LiveTv", "Programs"] | ["LiveTv", "Programs", "Recommended"]) => {
            let listings = l.cat.read().unwrap().listings.clone();
            let now = Utc::now();
            let date = |k: &str| {
                DateTime::parse_from_rfc3339(r.get(k))
                    .ok()
                    .map(|d| d.to_utc())
            };
            let (min_start, max_start) = (date("minstartdate"), date("maxstartdate"));
            let (min_end, max_end) = (date("minenddate"), date("maxenddate"));
            let channels = r.get("channelids");
            let channel_set: Option<HashSet<&str>> = (!channels.is_empty()).then(|| {
                channels
                    .split(',')
                    .filter(|id| !id.is_empty())
                    .take(256)
                    .collect()
            });
            let airing = r.get("isairing") == "true";
            let start = r.num("startindex").unwrap_or(0);
            let limit = r.num("limit");
            let unfiltered = !airing
                && channel_set.is_none()
                && min_start.is_none()
                && max_start.is_none()
                && min_end.is_none()
                && max_end.is_none();
            #[derive(Serialize)]
            struct ProgramsOut<'a> {
                #[serde(rename = "Items")]
                items: Vec<&'a Listing>,
                #[serde(rename = "TotalRecordCount")]
                total: usize,
                #[serde(rename = "StartIndex")]
                start: usize,
            }
            // Count matches in one pass while retaining only the requested page slice.
            let (items, total) = if unfiltered {
                let total = listings.len();
                let take = limit.unwrap_or(total);
                let end = start.saturating_add(take).min(total);
                let slice = if start < end {
                    listings[start..end].iter().collect()
                } else {
                    vec![]
                };
                (slice, total)
            } else {
                let take = limit.unwrap_or(usize::MAX);
                let mut total = 0usize;
                let mut items = Vec::with_capacity(take.min(256));
                for p in listings.iter() {
                    if (!airing || (p.start <= now && p.end > now))
                        && channel_set
                            .as_ref()
                            .is_none_or(|set| set.contains(p.channel.as_ref()))
                        && min_start.is_none_or(|d| p.start >= d)
                        && max_start.is_none_or(|d| p.start <= d)
                        && min_end.is_none_or(|d| p.end >= d)
                        && max_end.is_none_or(|d| p.end <= d)
                    {
                        if total >= start && items.len() < take {
                            items.push(p);
                        }
                        total += 1;
                    }
                }
                (items, total)
            };
            Ok(Json(ProgramsOut {
                items,
                total,
                start,
            })
            .into_response())
        }
        ("GET", ["LiveTv", "Programs", k]) => {
            let target = parse_listing_id(k).ok_or(MISS)?;
            let listings = l.cat.read().unwrap().listings.clone();
            let found = listings.iter().find(|p| p.id == target).ok_or(MISS)?;
            Ok(Json(found).into_response())
        }
        ("GET", ["DisplayPreferences", "livetv"]) => {
            ok(super::display_preferences("livetv", r.get("client")))
        }
        ("POST", ["DisplayPreferences", "livetv"]) => empty(),
        ("GET", ["LiveTv", "Status"]) => {
            a.admin(r, uid)?;
            let cat = l.cat.read().unwrap();
            let leases = l.leases.lock().unwrap();
            let counts = l.slots.count.lock().unwrap();
            let viewers = leases
                .values()
                .map(|d| json!({"UserId":d.uid,"ChannelId":d.channel}))
                .collect::<Vec<_>>();
            ok(json!({
                "Used": counts.used,
                "Limit": counts.limit,
                "Playlists": counts.playlists.iter().map(|(limit,used)|json!({"Limit":limit,"Used":used})).collect::<Vec<_>>(),
                "Viewers": viewers,
                "Guides": cat.status,
                "Channels": cat.channels.len()
            }))
        }
        ("POST", ["LiveTv", "Refresh"]) => {
            a.admin(r, uid)?;
            l.refresh().await?;
            empty()
        }
        ("POST" | "GET", ["Items", k, "PlaybackInfo"]) => {
            if r.get("autoopenlivestream").eq_ignore_ascii_case("false")
                || r.body["AutoOpenLiveStream"] == false
                || r.body["autoOpenLiveStream"] == false
            {
                // Carry the session through clients that only echo OpenToken.
                // The HLS capability is always generated separately at tune time.
                let session = id();
                let mut deferred = source(k, None, &[]);
                deferred["OpenToken"] = json!(format!("channel.{k}.{session}"));
                return ok(json!({"PlaySessionId":session,"MediaSources":[deferred]}));
            }
            let lease = l.join(a, r, k, uid, None, Open::Tune).await?;
            ok(json!({"PlaySessionId":lease,"MediaSources":[l.opened(&owner,&lease)?]}))
        }
        // What an upgrade of this lease would open. `Name` is null when nothing sharper exists.
        ("GET", ["LiveStreams", "Better"]) => {
            let better = l.better(&owner, key).await?;
            ok(json!({
                "Name": better.map(|b| b.2),
                "OpenToken": format!("better.{key}"),
            }))
        }
        ("POST", ["LiveStreams", "Open"]) => {
            let token = r.body["OpenToken"]
                .as_str()
                .or_else(|| r.body["openToken"].as_str())
                .unwrap_or_else(|| r.get("opentoken"));
            let (kind, value) = token.split_once('.').ok_or(BAD)?;
            // Some clients always call Open, even if PlaybackInfo already tuned.
            let key = match kind {
                "channel" => {
                    let (channel, session) = value
                        .split_once('.')
                        .map_or((value, None), |(k, s)| (k, Some(s)));
                    let session = session
                        .or_else(|| r.body["PlaySessionId"].as_str())
                        .or_else(|| r.body["playSessionId"].as_str())
                        .or_else(|| r.q.get("playsessionid").map(String::as_str))
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            Uuid::parse_str(s)
                                .map(|v| v.simple().to_string())
                                .map_err(|_| BAD)
                        })
                        .transpose()?;
                    l.join(a, r, &guid(channel), uid, session.as_deref(), Open::Tune)
                        .await?
                }
                "lease" => guid(value),
                "better" => {
                    let current = guid(value);
                    let (channel, url, _) = l.better(&owner, &current).await?.ok_or(MISS)?;
                    l.join(a, r, &channel, uid, None, Open::Beside(Some(url)))
                        .await?
                }
                // The channel's own feed again, beside its better picture.
                "standard" => {
                    let channel = {
                        let leases = l.leases.lock().unwrap();
                        let lease = leases
                            .get(&guid(value))
                            .filter(|x| x.owner == owner && x.available(&l.cfg))
                            .ok_or(NO)?;
                        lease.channel.clone()
                    };
                    l.join(a, r, &channel, uid, None, Open::Beside(None))
                        .await?
                }
                _ => return Err(BAD),
            };
            ok(json!({"MediaSource":l.opened(&owner,&key)?}))
        }
        ("POST", ["LiveStreams", "Close"]) | ("DELETE", ["Videos", "ActiveEncodings"]) => {
            let mut leases = l.leases.lock().unwrap();
            if key == r.get("playsessionid") && !key.is_empty() {
                leases.retain(|id, lease| {
                    lease.owner != owner
                        || (id != key && lease.play_session.as_deref() != Some(key))
                });
            } else if leases.get(key).is_some_and(|lease| lease.owner == owner) {
                leases.remove(key);
            }
            empty()
        }
        (
            "GET" | "HEAD",
            ["Items", k, "Images", "Primary"] | ["Items", k, "Images", "Primary", _],
        ) => logo(a, r, k, false).await,
        ("GET" | "HEAD", ["Videos", k, "segments", s]) => l.segment(&owner, k, key, s),
        (
            "HEAD",
            [
                "Videos",
                k,
                kind @ ("live.m3u8" | "master.m3u8" | "main.m3u8"),
            ],
        ) => l.serve(k, key.into(), &owner, kind, r),
        (
            "GET",
            [
                "Videos",
                k,
                kind @ ("live.m3u8" | "master.m3u8" | "main.m3u8" | "stream" | "stream.ts"),
            ],
        ) => {
            let token = if key.is_empty() {
                l.join(a, r, k, uid, None, Open::Tune).await?
            } else {
                key.into()
            };
            l.serve(k, token, &owner, kind, r)
        }
        _ => Err(MISS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirects_downgrade_https_only_on_opted_in_streams() {
        let u = |s: &str| Url::parse(s).unwrap();
        for downgrade in [false, true] {
            let ok = |from: &str, to: &str| hop_allowed(Some(&u(from)), &u(to), downgrade);
            assert!(ok("http://lan:8901/a", "http://10.0.0.2/b"));
            assert!(ok("http://a/x", "https://b/y"));
            assert!(ok("https://a/x", "https://b/y"));
            assert_eq!(ok("https://a/x", "http://b/y"), downgrade);
            assert!(!ok("http://a/x", "file:///etc/hosts"));
            assert!(!ok("https://a/x", "ftp://b/y"));
        }
        // Streams follow the setting. Playlists and guides always refuse.
        let downgrade = |cfg: V, stream: bool| {
            let cfg = serde_json::from_value::<Config>(cfg).unwrap();
            hop_allowed(
                Some(&u("https://a/x")),
                &u("http://b/y"),
                cfg.downgrade(stream),
            )
        };
        let on = json!({"allow_http_stream_redirects":true});
        let off = json!({"allow_http_stream_redirects":false});
        assert!(!downgrade(json!({}), true));
        assert!(!downgrade(off.clone(), true));
        assert!(downgrade(on.clone(), true));
        assert!(!downgrade(off, false));
        assert!(!downgrade(on, false));
    }
    #[test]
    fn failed_refresh_retries_with_backoff() {
        let minutes = (0..8)
            .map(|n| retry_after(n).as_secs() / 60)
            .collect::<Vec<_>>();
        assert_eq!(minutes, [240, 1, 2, 5, 15, 30, 60, 60]);
    }
    #[test]
    fn xmltv_times_accept_missing_zone_and_seconds() {
        let t = |s| xmltv_time(s).map(|d| d.to_rfc3339());
        assert_eq!(
            t("20261219070000 +0100").unwrap(),
            "2026-12-19T06:00:00+00:00"
        );
        assert_eq!(t("20261219070000").unwrap(), "2026-12-19T07:00:00+00:00");
        assert_eq!(
            t("202612190700 -0500").unwrap(),
            "2026-12-19T12:00:00+00:00"
        );
        assert!(t("bad").is_none() && t("2026121907").is_none());
    }
    fn gz(v: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        e.write_all(v).unwrap();
        e.finish().unwrap()
    }
    // Hand out one byte per read, so the gzip magic splits across reads.
    struct Drip(std::io::Cursor<Vec<u8>>);
    impl Read for Drip {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = out.len().min(1);
            self.0.read(&mut out[..n])
        }
    }
    fn decoded(v: Vec<u8>, max: u64) -> std::io::Result<String> {
        let mut s = String::new();
        decode(Drip(std::io::Cursor::new(v)), max)?.read_to_string(&mut s)?;
        Ok(s)
    }
    #[test]
    fn decode_sniffs_split_gzip_magic_concatenated_members_and_caps() {
        let two = [gz(b"<tv>"), gz(b"</tv>")].concat();
        assert_eq!(decoded(two, 64).unwrap(), "<tv></tv>");
        assert_eq!(decoded(b"<tv/>".to_vec(), 5).unwrap(), "<tv/>");
        assert_eq!(decoded(vec![0x1f], 5).unwrap(), "\u{1f}");
        assert_eq!(decoded(vec![], 5).unwrap(), "");
        // Too many decoded bytes fail; they are never cut short.
        assert!(decoded(b"<tv/>".to_vec(), 4).is_err());
        assert!(decoded(gz(&[b' '; 4 << 20]), 1 << 20).is_err());
    }
    #[test]
    fn guide_matches_ids_exactly_then_without_case_then_by_display_name() {
        let wanted: HashSet<String> = ["CNN.us", "Local News", "bbc", "Twin", "Plain"]
            .map(String::from)
            .into();
        let p = |ch: &str, title: &str| {
            format!(
                "<programme channel='{ch}' start='20261219070000' stop='20261219080000'><title>{title}</title></programme>"
            )
        };
        let doc = [
            "<?xml version='1.0'?><!DOCTYPE tv SYSTEM 'xmltv.dtd'><tv>".to_owned(),
            "<channel id='cnn.us'><display-name>CNN</display-name><icon src='javascript:x'/><icon src='https://img.test/cnn.png'/></channel>".into(),
            "<channel id='local.1'><display-name>Local &amp; More</display-name><display-name>LOCAL NEWS</display-name><icon src='http://img.test/local.png'></icon></channel>".into(),
            "<channel id='BBC'><display-name>bbc</display-name><icon src='https://img.test/folded.png'/></channel>".into(),
            "<channel id='bbc'><icon src='https://img.test/bbc.png'/></channel>".into(),
            "<channel id='t1'><display-name>Twin</display-name><icon src='https://img.test/t1.png'/></channel>".into(),
            "<channel id='t2'><display-name>Twin</display-name></channel>".into(),
            "<channel id='other'><display-name>Plain</display-name></channel>".into(),
            "<channel id='stranger'><icon src='https://img.test/stranger.png'/></channel>".into(),
            p("cnn.us", "Folded"),
            p("local.1", "Named"),
            p("BBC", "Lost to exact"),
            p("bbc", "Exact"),
            p("t1", "Ambiguous"),
            p("t2", "Ambiguous"),
            p("other", "Lost to exact"),
            p("Plain", "Exact"),
            p("stranger", "Unwanted"),
            "</tv>".into(),
        ]
        .concat();
        let (programs, icons) = guide(doc.as_bytes(), &wanted).unwrap();
        let mut icons = icons
            .iter()
            .map(|(w, u)| format!("{w}={u}"))
            .collect::<Vec<_>>();
        icons.sort();
        // Bad URLs are skipped, exact IDs beat folded ones, and ambiguous or
        // unwanted channels give no icon.
        assert_eq!(
            icons,
            [
                "CNN.us=https://img.test/cnn.png",
                "Local News=http://img.test/local.png",
                "bbc=https://img.test/bbc.png"
            ]
        );
        let mut got = programs
            .into_iter()
            .map(|p| format!("{}={}", p.guide, p.title))
            .collect::<Vec<_>>();
        got.sort();
        assert_eq!(
            got,
            [
                "CNN.us=Folded",
                "Local News=Named",
                "Plain=Exact",
                "bbc=Exact"
            ]
        );
    }
    async fn host(router: axum::Router) -> String {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(socket, router).await });
        base
    }
    fn provider() -> Live {
        Live::new(
            &Config {
                deadline_ms: 2000,
                ..Default::default()
            },
            false,
            String::new(),
        )
    }
    // About 160 MiB of XMLTV in 64 KiB chunks, more than the old 128 MiB cap.
    // Wanted programmes sit at both ends. With `zip`, every chunk is its own
    // gzip member.
    fn huge_guide(zip: bool) -> Body {
        const CHUNKS: usize = 2560;
        let filler = "<programme channel='other' start='20261219070000 +0000' stop='20261219080000 +0000'><title>Filler</title><desc>Lorem ipsum dolor sit amet</desc></programme>\n";
        let body = Bytes::from(filler.repeat((64 << 10) / filler.len()));
        let head = "<?xml version='1.0' encoding='UTF-8'?>\n<!DOCTYPE tv SYSTEM 'xmltv.dtd'>\n<tv><channel id='mapped'/><programme channel='mapped' start='20261219060000' stop='20261219070000'><title>First</title></programme>\n";
        let tail = "<programme channel='MAPPED' start='20261219080000' stop='20261219090000'><title>Folded</title></programme><programme channel='mapped' start='20261219090000' stop='20261219100000'><title>Last</title></programme></tv>\n";
        let pack = move |v: Bytes| if zip { Bytes::from(gz(&v)) } else { v };
        let (head, packed, tail) = (pack(head.into()), pack(body), pack(tail.into()));
        let chunks = (0..CHUNKS + 2).map(move |i| {
            Ok::<_, std::io::Error>(match i {
                0 => head.clone(),
                i if i <= CHUNKS => packed.clone(),
                _ => tail.clone(),
            })
        });
        Body::from_stream(futures_util::stream::iter(chunks))
    }
    #[tokio::test]
    async fn guides_larger_than_the_old_cap_stream_plain_and_gzipped() {
        let base = host(
            axum::Router::new()
                .route(
                    "/guide.xml",
                    axum::routing::get(|| async { huge_guide(false) }),
                )
                .route(
                    "/guide.gz",
                    axum::routing::get(|| async {
                        ([("content-encoding", "gzip")], huge_guide(true))
                    }),
                ),
        )
        .await;
        let live = provider();
        for path in ["/guide.xml", "/guide.gz"] {
            let wanted = Arc::new(HashSet::from(["mapped".to_owned()]));
            let got = live
                .provider
                .stream(&format!("{base}{path}"), GUIDE_MAX, move |r| {
                    guide(r, &wanted).map(|g| g.0)
                })
                .await
                .unwrap();
            // The exact ID wins, so the folded `MAPPED` programme is dropped.
            let titles = got.iter().map(|p| p.title.as_ref()).collect::<Vec<_>>();
            assert_eq!(titles, ["First", "Last"], "{path}");
        }
    }
    #[tokio::test]
    async fn cut_or_oversized_catalog_downloads_fail() {
        let cut = || async {
            let chunks = [
                Ok(Bytes::from("#EXTM3U\n#EXTINF:-1,A\nhttp://127.0.0.1:9/a\n")),
                Err(std::io::Error::other("reset")),
            ];
            Body::from_stream(futures_util::stream::iter(chunks))
        };
        let whole = || async { "#EXTM3U\n#EXTINF:-1,A\nhttp://127.0.0.1:9/a\n" };
        let base = host(
            axum::Router::new()
                .route("/cut", axum::routing::get(cut))
                .route("/whole", axum::routing::get(whole)),
        )
        .await;
        let live = provider();
        let parse = |r| {
            let mut out = Map::new();
            playlist(r, &mut out, 0).map(|()| out.len())
        };
        for (path, max, want) in [
            ("/whole", PLAYLIST_MAX, Ok(1)),
            ("/cut", PLAYLIST_MAX, Err(UP)),
            ("/whole", 16, Err(UP)),
        ] {
            let url = format!("{base}{path}");
            assert_eq!(live.provider.stream(&url, max, parse).await, want, "{path}");
        }
    }
    #[tokio::test]
    async fn tls_connection_handshake_deadline() {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = Url::parse(&format!("https://{}", socket.local_addr().unwrap())).unwrap();
        let live = Live::new(
            &Config {
                deadline_ms: 150,
                ..Default::default()
            },
            false,
            String::new(),
        );
        let stalled = tokio::spawn(async move {
            let (_socket, _peer) = socket.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(2)).await;
        });
        let result =
            tokio::time::timeout(Duration::from_millis(700), live.provider.open(target)).await;
        assert!(matches!(result, Ok(Err(DEAD))));
        stalled.abort();
    }
    #[test]
    fn compact_listings_preserve_program_ids_and_dto_shape() {
        assert!(std::mem::size_of::<Listing>() <= 96);
        let mut cat = Catalog::default();
        let ch_id = hash("ch1")[..32].to_owned();
        cat.channels.insert(
            ch_id.clone(),
            Channel {
                playlist: 0,
                url: Url::parse("http://127.0.0.1:9/ch1").unwrap(),
                guide: "ch1".into(),
                number: 1,
                tvg_logo: None,
                logo: None,
                data: json!({}),
                search: Default::default(),
            },
        );
        let start = DateTime::parse_from_rfc3339("2026-12-23T12:00:00Z")
            .unwrap()
            .to_utc();
        let end = DateTime::parse_from_rfc3339("2026-12-23T13:00:00Z")
            .unwrap()
            .to_utc();
        cat.guides.push(vec![Program {
            guide: Arc::from("ch1"),
            title: "Morning News".into(),
            start,
            end,
        }]);
        let built = listings(&cat, &Map::new());
        assert_eq!(built.len(), 1);
        let want_id = &hash(&format!("{ch_id}{}", start.to_rfc3339()))[..32];
        assert_eq!(parse_listing_id(want_id), Some(built[0].id));
        assert!(parse_listing_id("not-a-hex-id").is_none());
        assert!(parse_listing_id("+a000000000000000000000000000000").is_none());
        let dto = serde_json::to_value(&built[0]).unwrap();
        assert_eq!(
            dto,
            json!({
                "Id": want_id,
                "Type": "Program",
                "ChannelId": ch_id,
                "Name": "Morning News",
                "StartDate": start.to_rfc3339(),
                "EndDate": end.to_rfc3339(),
            })
        );
    }
}
