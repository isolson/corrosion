// Minimal container header readers. Read only the boxes or elements that hold
// track codecs, dimensions, channels, duration and chapters. Seek past sample tables,
// media data, cues, tags and clusters. Return None on any malformed input.
use serde_json::{Value as V, json};
use std::{fs::File, os::unix::fs::FileExt};

// Largest single header box or element read into memory.
pub(crate) const LIMIT: u64 = 1 << 20;
// Most sibling boxes or elements visited before giving up.
const STEPS: usize = 256;
// Jellyfin clients read RunTimeTicks as a signed 64-bit value.
const MAX_TICKS: u64 = i64::MAX as u64;

pub(crate) fn read(f: &File, at: u64, len: u64) -> Option<Vec<u8>> {
    if len > LIMIT {
        return None;
    }
    let mut buf = vec![0; len as usize];
    f.read_exact_at(&mut buf, at).ok()?;
    Some(buf)
}
pub(crate) fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, x| n << 8 | u64::from(*x))
}
pub(crate) fn at(b: &[u8], i: usize, n: usize) -> Option<u64> {
    b.get(i..i.checked_add(n)?).map(be)
}

pub struct Tracks {
    pub streams: Vec<V>,
    pub ticks: u64,
    // Jellyfin ChapterInfo: StartPositionTicks and Name, in start order.
    pub chapters: Vec<V>,
}
// Most chapters kept per file.
const CHAPTERS: usize = 512;
fn chapters(mut list: Vec<(u64, String)>) -> Vec<V> {
    list.sort_by_key(|c| c.0);
    list.truncate(CHAPTERS);
    list.into_iter()
        .map(|(t, name)| {
            let name = name.trim_end_matches('\0').trim();
            json!({"StartPositionTicks": t.min(MAX_TICKS), "Name": (!name.is_empty()).then_some(name)})
        })
        .collect()
}
fn stream(kind: &str, codec: &str, size: Option<(u64, u64)>, channels: Option<u64>) -> V {
    json!({"Type":kind,"Codec":codec,"Width":size.map(|s|s.0),"Height":size.map(|s|s.1),"Channels":channels})
}

// ISO BMFF (mp4, m4v, mov). Visit moov/trak/mdia/minf/stbl/stsd only.
pub fn mp4(f: &File, len: u64) -> Option<Tracks> {
    let (start, end) = boxes(f, 0, len)
        .find(|b| &b.0 == b"moov")
        .map(|b| (b.1, b.2))?;
    let mut out = Tracks {
        streams: vec![],
        ticks: 0,
        chapters: vec![],
    };
    for (kind, from, to) in boxes(f, start, end) {
        match &kind {
            b"mvhd" => {
                let b = read(f, from, (to - from).min(32))?;
                let (scale, duration) = if b.first() == Some(&1) {
                    (at(&b, 20, 4)?, at(&b, 24, 8)?)
                } else {
                    (at(&b, 12, 4)?, at(&b, 16, 4)?)
                };
                if scale > 0 && duration != u64::from(u32::MAX) && duration != u64::MAX {
                    let ticks = u128::from(duration) * 10_000_000 / u128::from(scale);
                    out.ticks = ticks.min(MAX_TICKS.into()) as u64;
                }
            }
            b"udta" => {
                if let Some((a, b)) = find(f, from, to, &[b"chpl"]) {
                    out.chapters = chapters(chpl(f, a, b).unwrap_or_default());
                }
            }
            _ => {}
        }
    }
    out.streams = tracks(f, start, end).into_iter().map(|t| t.0).collect();
    Some(out)
}
// Recognized media tracks in file order with their box bounds. A QuickTime
// chapter track, which another track names in tref/chap, holds chapter titles,
// not subtitles, so it is left out.
pub(crate) fn tracks(f: &File, start: u64, end: u64) -> Vec<(V, u64, u64)> {
    let traks: Vec<(u64, u64)> = boxes(f, start, end)
        .filter(|b| &b.0 == b"trak")
        .map(|b| (b.1, b.2))
        .collect();
    let chapter_ids: Vec<u64> = traks
        .iter()
        .filter_map(|&(a, b)| find(f, a, b, &[b"tref", b"chap"]))
        .filter_map(|(a, b)| read(f, a, b - a))
        .flat_map(|ids| {
            ids.as_chunks::<4>()
                .0
                .iter()
                .map(|id| be(id))
                .collect::<Vec<_>>()
        })
        .collect();
    traks
        .into_iter()
        .filter(|&(a, b)| {
            chapter_ids.is_empty() || track_id(f, a, b).is_none_or(|id| !chapter_ids.contains(&id))
        })
        .filter_map(|(a, b)| {
            let mut s = track(f, a, b)?;
            if s["Type"] == "Audio" {
                mp4_udta(f, a, b, &mut s);
                // FFmpeg can store the only track label after the 24-byte hdlr header.
                if s["Title"].is_null()
                    && let Some((start, end)) = find(f, a, b, &[b"mdia", b"hdlr"])
                    && end - start > 24
                    && let Some(name) = read(f, start + 24, end - start - 24)
                {
                    set_audio_title(&mut s, &name);
                }
            }
            Some((s, a, b))
        })
        .collect()
}
// udta/name holds the track title as plain text. udta/kind holds a DASH role.
fn mp4_udta(f: &File, from: u64, to: u64, s: &mut V) {
    let Some((a, b)) = find(f, from, to, &[b"udta"]) else {
        return;
    };
    for (kind, a, b) in boxes(f, a, b) {
        let Some(text) = read(f, a, b - a) else {
            continue;
        };
        match &kind {
            b"name" => set_audio_title(s, &text),
            b"kind" if text.split(|c| *c == 0).any(|v| v == b"commentary") => {
                s["IsCommentary"] = json!(true)
            }
            _ => {}
        }
    }
}
fn set_audio_title(s: &mut V, text: &[u8]) {
    let title = String::from_utf8_lossy(text);
    let title = title.trim_matches('\0').trim();
    if !title.is_empty() {
        s["Title"] = json!(title);
    }
}
// tkhd track_ID: after version, flags and two timestamps of 4 or 8 bytes.
fn track_id(f: &File, from: u64, to: u64) -> Option<u64> {
    let (a, _) = find(f, from, to, &[b"tkhd"])?;
    let head = read(f, a, 24)?;
    at(&head, if head.first() == Some(&1) { 20 } else { 12 }, 4)
}
// Nero chapter list, written by ffmpeg and mp4v2: version and flags, a reserved
// word in version 1, a count, then a 100 ns start and a length-prefixed title each.
fn chpl(f: &File, from: u64, to: u64) -> Option<Vec<(u64, String)>> {
    let b = read(f, from, to - from)?;
    let mut i = if *b.first()? >= 1 { 8 } else { 4 };
    let count = *b.get(i)?;
    i += 1;
    let mut out = vec![];
    for _ in 0..count {
        let start = at(&b, i, 8)?;
        let len = usize::from(*b.get(i + 8)?);
        let title = b.get(i + 9..i + 9 + len)?;
        out.push((start, String::from_utf8_lossy(title).into_owned()));
        i += 9 + len;
    }
    Some(out)
}
// Yield (type, body start, body end) for each box in [from, to).
pub(crate) fn boxes(
    f: &File,
    from: u64,
    to: u64,
) -> impl Iterator<Item = ([u8; 4], u64, u64)> + '_ {
    let mut pos = from;
    std::iter::from_fn(move || {
        let head = read(f, pos, 16.min(to.checked_sub(pos)?)).filter(|h| h.len() >= 8)?;
        let (size, body) = match at(&head, 0, 4)? {
            0 => (to - pos, 8),
            1 => (at(&head, 8, 8)?, 16),
            n => (n, 8),
        };
        let end = pos.checked_add(size).filter(|e| size >= body && *e <= to)?;
        let item = (head[4..8].try_into().ok()?, pos + body, end);
        pos = end;
        Some(item)
    })
    .take(STEPS)
}
pub(crate) fn find(f: &File, from: u64, to: u64, path: &[&[u8; 4]]) -> Option<(u64, u64)> {
    let Some((first, rest)) = path.split_first() else {
        return Some((from, to));
    };
    let (_, a, b) = boxes(f, from, to).find(|b| &&b.0 == first)?;
    find(f, a, b, rest)
}
pub(crate) fn track(f: &File, from: u64, to: u64) -> Option<V> {
    let (a, b) = find(f, from, to, &[b"mdia"])?;
    let (h, _) = find(f, a, b, &[b"hdlr"])?;
    let kind = match read(f, h + 8, 4)?.as_slice() {
        b"vide" => "Video",
        b"soun" => "Audio",
        b"sbtl" | b"text" | b"subt" => "Subtitle",
        _ => return None,
    };
    let (s, e) = find(f, a, b, &[b"minf", b"stbl", b"stsd"])?;
    let stsd = read(f, s, e - s)?;
    // Full box header and entry count, then the first sample entry.
    let entry = stsd.get(8..)?;
    let entry = entry.get(..(at(entry, 0, 4)? as usize).min(entry.len()))?;
    let fourcc = entry.get(4..8)?;
    let body = entry.get(8..)?;
    if kind == "Subtitle" {
        let codec = match fourcc {
            b"tx3g" | b"text" => "mov_text".into(),
            b"wvtt" => "webvtt".into(),
            other => fourcc_name(other),
        };
        let mut s = stream(kind, &codec, None, None);
        // mdhd packs ISO 639-2 into three 5-bit letters. Lower values are
        // Macintosh codes, where 0 is English. Anything else, such as the
        // unspecified 0x7FFF, is undetermined.
        let (m, me) = find(f, a, b, &[b"mdhd"])?;
        let head = read(f, m, (me - m).min(36))?;
        let code = at(&head, if head.first() == Some(&1) { 32 } else { 20 }, 2);
        let letters = code.map(|c| [10, 5, 0].map(|n| (c >> n & 0x1F) as u8));
        s["Language"] = json!(match (code, letters) {
            (Some(0), _) => "eng".into(),
            (Some(0x400..), Some(l)) if l.iter().all(|x| (1..=26).contains(x)) => {
                l.iter().map(|x| char::from(x + 0x60)).collect::<String>()
            }
            _ => "und".into(),
        });
        // FFmpeg, and so Jellyfin, reads an enabled track as the default.
        let (t, _) = find(f, from, to, &[b"tkhd"])?;
        s["IsDefault"] = json!(at(&read(f, t, 4)?, 3, 1)? & 1 == 1);
        s["IsForced"] = json!(false);
        s["IsExternal"] = json!(false);
        s["IsTextSubtitleStream"] = json!(matches!(fourcc, b"tx3g" | b"text" | b"wvtt"));
        return Some(s);
    }
    if kind == "Video" {
        let size = at(body, 24, 2).zip(at(body, 26, 2));
        let codec = match fourcc {
            b"avc1" | b"avc3" | b"dva1" | b"dvav" => "h264",
            b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => "hevc",
            b"vp09" => "vp9",
            b"av01" => "av1",
            other => return Some(stream(kind, &fourcc_name(other), size, None)),
        };
        let mut s = stream(kind, codec, Some(size?), None);
        // Child boxes follow the 78-byte VisualSampleEntry fields.
        let config = [b"dvcC", b"dvvC", b"dvwC"]
            .into_iter()
            .find_map(|name| children(body.get(78..)?, name));
        let tagged = matches!(fourcc, b"dva1" | b"dvav" | b"dvh1" | b"dvhe");
        if tagged || config.is_some() {
            dolby_vision(&mut s, fourcc, config);
        }
        return Some(s);
    }
    // AudioSampleEntry: QuickTime versions 1 and 2 extend the fixed fields.
    let fixed = match at(body, 8, 2)? {
        1 => 44,
        2 => 64,
        _ => 28,
    };
    let count = at(body, 16, 2)?;
    let child = |name: &[u8; 4]| children(body.get(fixed..)?, name);
    let (codec, channels) = match fourcc {
        b"mp4a" => {
            let (codec, conf) = child(b"esds").and_then(esds).unwrap_or(("aac", 0));
            (
                codec,
                Some(match conf {
                    1..=6 => conf,
                    7 => 8,
                    _ => count,
                }),
            )
        }
        b"ac-3" => (
            "ac3",
            child(b"dac3").and_then(|d| ac3(d, 1)).or(Some(count)),
        ),
        b"ec-3" => (
            "eac3",
            child(b"dec3").and_then(|d| ac3(d, 2)).or(Some(count)),
        ),
        b"dtsc" | b"dtsh" | b"dtsl" | b"dtse" | b"dtsx" => ("dts", Some(count)),
        b"Opus" => ("opus", Some(count)),
        b"fLaC" => ("flac", Some(count)),
        other => return Some(stream(kind, &fourcc_name(other), None, Some(count))),
    };
    Some(stream(kind, codec, None, channels))
}
// Dolby Vision configuration record: dv_profile is the top 7 bits of byte 2 and
// dv_bl_signal_compatibility_id is the top 4 bits of byte 4. Range names follow Jellyfin.
// Only a cross-compatible base layer plays without a Dolby Vision decoder.
fn dolby_vision(s: &mut V, fourcc: &[u8], config: Option<&[u8]>) {
    let profile = config.and_then(|c| c.get(2)).map(|b| b >> 1);
    let compat = config.and_then(|c| c.get(4)).map(|b| b >> 4);
    let (range, kind) = match compat {
        Some(1 | 6) => ("HDR", "DOVIWithHDR10"),
        Some(2) => ("SDR", "DOVIWithSDR"),
        Some(4) => ("HDR", "DOVIWithHLG"),
        _ => ("HDR", "DOVI"),
    };
    s["CodecTag"] = json!(fourcc_name(fourcc));
    s["VideoRange"] = json!(range);
    s["VideoRangeType"] = json!(kind);
    s["DvProfile"] = json!(profile);
    s["DvBlSignalCompatibilityId"] = json!(compat);
}
fn fourcc_name(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim().to_ascii_lowercase()
}
// Find a child box body in an in-memory buffer.
pub(crate) fn children<'a>(mut b: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    while b.len() >= 8 {
        let size = (at(b, 0, 4)? as usize).clamp(8, b.len());
        if &b[4..8] == name {
            return b.get(8..size);
        }
        b = &b[size..];
    }
    None
}
// ES_Descriptor -> DecoderConfigDescriptor -> AudioSpecificConfig channel configuration.
fn esds(b: &[u8]) -> Option<(&'static str, u64)> {
    let mut i = 4;
    let desc = |i: &mut usize, tag: u8| -> Option<()> {
        (*b.get(*i)? == tag).then_some(())?;
        *i += 1;
        for _ in 0..4 {
            *i += 1;
            if b.get(*i - 1)? & 0x80 == 0 {
                break;
            }
        }
        Some(())
    };
    desc(&mut i, 3)?;
    let flags = *b.get(i + 2)?;
    i += 3;
    if flags & 0x80 != 0 {
        i += 2
    }
    if flags & 0x40 != 0 {
        i += 1 + usize::from(*b.get(i)?)
    }
    if flags & 0x20 != 0 {
        i += 2
    }
    desc(&mut i, 4)?;
    let codec = match b.get(i)? {
        0x69 | 0x6B => return Some(("mp3", 0)),
        0xA5 => return Some(("ac3", 0)),
        0xA6 => return Some(("eac3", 0)),
        // DTS core, DTS-HD High Resolution, DTS-HD Master Audio and DTS Express.
        0xA9..=0xAC => return Some(("dts", 0)),
        0xAD => return Some(("opus", 0)),
        _ => "aac",
    };
    i += 13;
    desc(&mut i, 5)?;
    let bits = (0..8).fold(0, |n, k| n << 8 | u64::from(*b.get(i + k).unwrap_or(&0)));
    let mut pos = 0;
    let mut take = |n: u32| {
        let v = (bits << pos) >> (64 - n);
        pos += n;
        v
    };
    if take(5) == 31 {
        take(6);
    }
    if take(4) == 15 {
        take(24);
    }
    Some((codec, take(4)))
}
// dac3 (offset 1) and dec3 (offset 2): acmod and lfeon of the first substream.
fn ac3(b: &[u8], offset: usize) -> Option<u64> {
    let v = at(b, offset, 2)?;
    let (acmod, lfe) = if offset == 1 {
        ((v >> 11) & 7, (v >> 10) & 1)
    } else {
        ((v >> 1) & 7, v & 1)
    };
    Some([2, 1, 2, 3, 3, 4, 4, 5][acmod as usize] + lfe)
}

// Matroska and WebM. Read EBML Info and Tracks; stop at the first cluster
// and use SeekHead positions for anything not seen yet.
pub fn mkv(f: &File, len: u64) -> Option<Tracks> {
    let MkvHead {
        info,
        tracks,
        chapters: list,
        ..
    } = mkv_head(f, len)?;
    let mut out = Tracks {
        streams: vec![],
        ticks: 0,
        chapters: list.map(|l| chapters(mkv_chapters(&l))).unwrap_or_default(),
    };
    if let Some(info) = info {
        let scale = ebml(&info)
            .find(|e| e.0 == 0x2AD7B1)
            .map_or(1_000_000, |e| be(e.1));
        if let Some((_, d)) = ebml(&info).find(|e| e.0 == 0x4489) {
            let d = match d.len() {
                4 => f64::from(f32::from_bits(be(d) as u32)),
                8 => f64::from_bits(be(d)),
                _ => 0.,
            };
            // The float cast maps NaN and negatives to 0 and saturates infinity.
            out.ticks = ((d * scale as f64 / 100.) as u64).min(MAX_TICKS);
        }
    }
    for (_, entry) in ebml(&tracks).filter(|e| e.0 == 0xAE) {
        let uint = |b: &[u8], id| ebml(b).find(|e| e.0 == id).map(|e| be(e.1));
        let kind = match uint(entry, 0x83).unwrap_or(0) {
            1 => "Video",
            2 => "Audio",
            3 => "Complex",
            0x10 => "Logo",
            0x11 => "Subtitle",
            0x12 => "Buttons",
            0x20 => "Control",
            0x21 => "Metadata",
            _ => "Unknown",
        };
        let id = ebml(entry)
            .find(|e| e.0 == 0x86)
            .map(|e| {
                String::from_utf8_lossy(e.1)
                    .trim_end_matches('\0')
                    .to_owned()
            })
            .unwrap_or_default();
        // VfW tracks name the codec in BITMAPINFOHEADER.biCompression.
        let fourcc = ebml(entry)
            .find(|e| e.0 == 0x63A2)
            .and_then(|e| e.1.get(16..20))
            .map(fourcc_name);
        let codec = codec(&id, fourcc.as_deref());
        let video = ebml(entry).find(|e| e.0 == 0xE0).map(|e| e.1);
        let audio = ebml(entry).find(|e| e.0 == 0xE1).map(|e| e.1);
        let size = video.map(|v| (uint(v, 0xB0).unwrap_or(0), uint(v, 0xBA).unwrap_or(0)));
        let channels = audio.map(|a| uint(a, 0x9F).unwrap_or(1));
        let mut s = stream(kind, &codec, size, channels);
        let text = |id| {
            ebml(entry).find(|e| e.0 == id).map(|e| {
                String::from_utf8_lossy(e.1)
                    .trim_end_matches('\0')
                    .to_owned()
            })
        };
        if kind == "Audio" {
            if let Some(title) = text(0x536E) {
                s["Title"] = json!(title)
            }
            if uint(entry, 0x55AF) == Some(1) {
                s["IsCommentary"] = json!(true)
            }
        }
        if kind == "Subtitle" {
            // Matroska defaults: English, default on, forced off.
            s["Language"] = json!(text(0x22B59C).or(text(0x22B59D)).unwrap_or("eng".into()));
            if let Some(title) = text(0x536E) {
                s["Title"] = json!(title)
            }
            s["IsDefault"] = json!(uint(entry, 0x88).unwrap_or(1) == 1);
            s["IsForced"] = json!(uint(entry, 0x55AA).unwrap_or(0) == 1);
            s["IsExternal"] = json!(false);
            s["IsTextSubtitleStream"] = json!(text_codec(&codec) && encoding(entry).is_some());
        }
        out.streams.push(s);
    }
    Some(out)
}
// Matroska chapters of the default edition, else the first visible one.
// Ordered editions play segments out of file order, so their times are skipped.
fn mkv_chapters(list: &[u8]) -> Vec<(u64, String)> {
    let uint = |b: &[u8], id, or| ebml(b).find(|e| e.0 == id).map_or(or, |e| be(e.1));
    let editions: Vec<&[u8]> = ebml(list)
        .filter(|e| e.0 == 0x45B9)
        .map(|e| e.1)
        .filter(|e| uint(e, 0x45DD, 0) == 0)
        .collect();
    let Some(edition) = editions
        .iter()
        .find(|e| uint(e, 0x45DB, 0) == 1)
        .or_else(|| editions.iter().find(|e| uint(e, 0x45BD, 0) == 0))
    else {
        return vec![];
    };
    ebml(edition)
        .filter(|e| e.0 == 0xB6)
        .map(|e| e.1)
        .filter(|atom| uint(atom, 0x98, 0) == 0 && uint(atom, 0x4598, 1) == 1)
        .filter_map(|atom| {
            let start = ebml(atom).find(|e| e.0 == 0x91).map(|e| be(e.1))?;
            let name = ebml(atom)
                .find(|e| e.0 == 0x80)
                .and_then(|d| ebml(d.1).find(|e| e.0 == 0x85))
                .map(|e| String::from_utf8_lossy(e.1).into_owned())
                .unwrap_or_default();
            Some((start / 100, name))
        })
        .collect()
}
// Segment body bounds and the Info, Tracks and Chapters element bodies.
pub(crate) struct MkvHead {
    pub seg: u64,
    pub end: u64,
    pub info: Option<Vec<u8>>,
    pub tracks: Vec<u8>,
    pub chapters: Option<Vec<u8>>,
}
pub(crate) fn mkv_head(f: &File, len: u64) -> Option<MkvHead> {
    let (id, start, size) = vint_head(f, 0)?;
    if id != 0x1A45DFA3 {
        return None;
    }
    let (id, seg, size) = vint_head(f, start.checked_add(size?)?)?;
    if id != 0x18538067 {
        return None;
    }
    let end = size
        .and_then(|s| seg.checked_add(s))
        .unwrap_or(len)
        .min(len);
    let (mut info, mut tracks, mut chapters, mut seeks) = (None, None, None, vec![]);
    let mut pos = seg;
    for _ in 0..STEPS {
        if info.is_some() && tracks.is_some() && chapters.is_some() {
            break;
        }
        let Some((id, body, size)) = vint_head(f, pos).filter(|h| h.1 < end) else {
            break;
        };
        let Some(size) = size else { break };
        match id {
            0x1549A966 => info = read(f, body, size),
            0x1654AE6B => tracks = read(f, body, size),
            0x1043A770 => chapters = read(f, body, size),
            0x114D9B74 => {
                let head = read(f, body, size).unwrap_or_default();
                for (_, seek) in ebml(&head).filter(|e| e.0 == 0x4DBB) {
                    let field = |id| ebml(seek).find(|x| x.0 == id).map(|x| be(x.1));
                    if let (Some(t), Some(off)) = (field(0x53AB), field(0x53AC)) {
                        seeks.push((t, off))
                    }
                }
            }
            0x1F43B675 => break,
            _ => {}
        }
        pos = body.checked_add(size)?;
    }
    let load = |want: u64| -> Option<Vec<u8>> {
        let (_, off) = seeks.iter().find(|s| s.0 == want)?;
        let (id, body, size) = vint_head(f, seg.checked_add(*off)?)?;
        (id == want).then_some(())?;
        read(f, body, size?)
    };
    let info = info.or_else(|| load(0x1549A966));
    let tracks = tracks.or_else(|| load(0x1654AE6B))?;
    let chapters = chapters.or_else(|| load(0x1043A770));
    Some(MkvHead {
        seg,
        end,
        info,
        tracks,
        chapters,
    })
}
// Track content encodings the subtitle reader can undo. None for anything
// else, such as encryption or a chain of encodings.
pub(crate) enum Encoding {
    Plain,
    Zlib,
    // Header stripping: prepend these bytes to every frame.
    Strip(Vec<u8>),
}
pub(crate) fn encoding(entry: &[u8]) -> Option<Encoding> {
    let Some((_, list)) = ebml(entry).find(|e| e.0 == 0x6D80) else {
        return Some(Encoding::Plain);
    };
    let mut all = ebml(list).filter(|e| e.0 == 0x6240);
    let (Some((_, enc)), None) = (all.next(), all.next()) else {
        return None;
    };
    let uint = |b: &[u8], id, or| ebml(b).find(|e| e.0 == id).map_or(or, |e| be(e.1));
    // Type 0 is compression. Scope bit 1 covers frame contents.
    if uint(enc, 0x5033, 0) != 0 || uint(enc, 0x5032, 1) & 1 == 0 {
        return None;
    }
    let comp = ebml(enc).find(|e| e.0 == 0x5034)?.1;
    match uint(comp, 0x4254, 0) {
        0 => Some(Encoding::Zlib),
        3 => Some(Encoding::Strip(
            ebml(comp)
                .find(|e| e.0 == 0x4255)
                .map(|e| e.1.to_vec())
                .unwrap_or_default(),
        )),
        _ => None,
    }
}
// Subtitle codecs that convert to WebVTT.
pub(crate) fn text_codec(codec: &str) -> bool {
    matches!(codec, "subrip" | "ass" | "webvtt" | "mov_text")
}
// Jellyfin codec names for Matroska codec IDs, so device profiles match.
// Names that are already normalized map to themselves.
pub fn codec(id: &str, fourcc: Option<&str>) -> String {
    let name = match id {
        "V_MPEG4/ISO/AVC" => "h264",
        "V_MPEGH/ISO/HEVC" => "hevc",
        "V_VP9" => "vp9",
        "V_VP8" => "vp8",
        "V_AV1" => "av1",
        "V_MPEG1" => "mpeg1video",
        "V_MPEG2" => "mpeg2video",
        "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/AP" => "mpeg4",
        "V_THEORA" => "theora",
        "V_MS/VFW/FOURCC" => {
            return match fourcc.map(str::to_ascii_uppercase).as_deref() {
                Some("XVID" | "DIVX" | "DX50" | "FMP4" | "MP4V") => "mpeg4".into(),
                Some("H264" | "X264" | "AVC1") => "h264".into(),
                Some("WVC1") => "vc1".into(),
                Some("MP43") => "msmpeg4v3".into(),
                Some(f) if f.bytes().all(|b| b.is_ascii_alphanumeric()) => f.to_lowercase(),
                _ => "vfw".into(),
            };
        }
        "A_FLAC" => "flac",
        "A_TRUEHD" => "truehd",
        "A_AC3" => "ac3",
        "A_EAC3" => "eac3",
        "A_OPUS" => "opus",
        "A_VORBIS" => "vorbis",
        "A_MPEG/L3" => "mp3",
        "A_MPEG/L2" => "mp2",
        "A_ALAC" => "alac",
        "S_TEXT/UTF8" => "subrip",
        "S_TEXT/ASS" | "S_TEXT/SSA" | "S_ASS" | "S_SSA" => "ass",
        "S_TEXT/WEBVTT" | "D_WEBVTT/SUBTITLES" | "D_WEBVTT/CAPTIONS" | "D_WEBVTT/DESCRIPTIONS" => {
            "webvtt"
        }
        "S_HDMV/PGS" => "pgssub",
        "S_VOBSUB" => "dvdsub",
        _ if id.starts_with("A_AAC") => "aac",
        _ if id.starts_with("A_DTS") => "dts",
        _ if id.starts_with("A_PCM/") => "pcm",
        _ => id,
    };
    name.into()
}
// EBML variable-length integer at b[0..]: (value, length). Keep the marker for IDs.
pub(crate) fn vint(b: &[u8], id: bool) -> Option<(u64, usize)> {
    let first = *b.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 || (id && n > 4) {
        return None;
    }
    let mut v = be(b.get(..n)?);
    if !id {
        v &= (1u64 << (7 * n)) - 1;
        if v == (1u64 << (7 * n)) - 1 {
            return Some((u64::MAX, n));
        }
    }
    Some((v, n))
}
// Element header at file offset: (id, body offset, size or None if unknown).
pub(crate) fn vint_head(f: &File, pos: u64) -> Option<(u64, u64, Option<u64>)> {
    let mut b = [0; 12];
    let got = f.read_at(&mut b, pos).ok()?;
    let b = &b[..got];
    let (id, a) = vint(b, true)?;
    let (size, c) = vint(b.get(a..)?, false)?;
    Some((id, pos + (a + c) as u64, (size != u64::MAX).then_some(size)))
}
// Iterate child elements of an in-memory element body.
pub(crate) fn ebml(mut b: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        let (id, a) = vint(b, true)?;
        let (size, c) = vint(b.get(a..)?, false)?;
        let start = a + c;
        let end = usize::try_from(size)
            .ok()
            .and_then(|s| start.checked_add(s))
            .unwrap_or(b.len())
            .min(b.len());
        let body = b.get(start..end)?;
        b = &b[end..];
        Some((id, body))
    })
    .take(STEPS * 16)
}
#[cfg(test)]
mod tests {
    use super::codec;
    #[test]
    fn matroska_codec_ids_use_jellyfin_names() {
        for (id, name) in [
            ("A_FLAC", "flac"),
            ("A_TRUEHD", "truehd"),
            ("A_AC3", "ac3"),
            ("A_EAC3", "eac3"),
            ("A_DTS", "dts"),
            ("A_DTS/LOSSLESS", "dts"),
            ("A_AAC", "aac"),
            ("A_AAC/MPEG4/LC", "aac"),
            ("A_OPUS", "opus"),
            ("A_VORBIS", "vorbis"),
            ("A_MPEG/L3", "mp3"),
            ("A_MPEG/L2", "mp2"),
            ("A_PCM/INT/LIT", "pcm"),
            ("A_ALAC", "alac"),
            ("V_MPEG4/ISO/AVC", "h264"),
            ("V_MPEGH/ISO/HEVC", "hevc"),
            ("V_VP9", "vp9"),
            ("V_VP8", "vp8"),
            ("V_AV1", "av1"),
            ("V_MPEG2", "mpeg2video"),
            ("V_MPEG4/ISO/ASP", "mpeg4"),
            ("S_TEXT/UTF8", "subrip"),
            ("S_TEXT/ASS", "ass"),
            ("S_TEXT/SSA", "ass"),
            ("S_TEXT/WEBVTT", "webvtt"),
            ("D_WEBVTT/SUBTITLES", "webvtt"),
            ("S_HDMV/PGS", "pgssub"),
            ("S_VOBSUB", "dvdsub"),
            // Already normalized names are stable.
            ("hevc", "hevc"),
            ("aac", "aac"),
        ] {
            assert_eq!(codec(id, None), name, "{id}");
        }
        for (fourcc, name) in [
            (Some("xvid"), "mpeg4"),
            (Some("DIVX"), "mpeg4"),
            (Some("h264"), "h264"),
            (Some("wmv3"), "wmv3"),
            (Some("x/y"), "vfw"),
            (None, "vfw"),
        ] {
            assert_eq!(codec("V_MS/VFW/FOURCC", fourcc), name);
        }
    }
}
