// Embedded text subtitles to WebVTT. One pass converts every text track of a
// Matroska or MP4 file. Blocks of other tracks are skipped by their headers,
// so video and audio data never enters memory. Return None on a file the
// header readers reject.
use crate::container::{self, Encoding, LIMIT, at, be, boxes, children, ebml, find, read, vint};
use std::{fs::File, io::Read};

// Cue text and bookkeeping kept from one file, in bytes.
const BUDGET: usize = 16 << 20;
// Bookkeeping charged per cue, so many tiny cues still hit the budget.
const CUE_COST: usize = 64;
// Samples read from one MP4 track.
const SAMPLES: u64 = 1 << 18;
// How long a cue without a duration stays up, in milliseconds.
const LINGER: u64 = 5_000;

// Times in milliseconds.
struct Cue {
    start: u64,
    end: Option<u64>,
    text: String,
}
// (stream index, WebVTT) for every text subtitle stream in the file.
pub fn extract(f: &File, len: u64, matroska: bool) -> Option<Vec<(usize, String)>> {
    let tracks = if matroska { mkv(f, len)? } else { mp4(f, len)? };
    Some(tracks.into_iter().map(|(i, cues)| (i, vtt(cues))).collect())
}

struct Text {
    index: usize,
    number: u64,
    codec: String,
    encoding: Encoding,
    cues: Vec<Cue>,
}
fn mkv(f: &File, len: u64) -> Option<Vec<(usize, Vec<Cue>)>> {
    let head = container::mkv_head(f, len)?;
    let scale = head
        .info
        .as_deref()
        .and_then(|i| ebml(i).find(|e| e.0 == 0x2AD7B1))
        .map_or(1_000_000, |e| be(e.1));
    // Track entries in order, so the position is the stream index.
    let mut texts = vec![];
    for (index, (_, entry)) in ebml(&head.tracks).filter(|e| e.0 == 0xAE).enumerate() {
        let uint = |id| ebml(entry).find(|e| e.0 == id).map(|e| be(e.1));
        let id = ebml(entry)
            .find(|e| e.0 == 0x86)
            .map(|e| {
                String::from_utf8_lossy(e.1)
                    .trim_end_matches('\0')
                    .to_owned()
            })
            .unwrap_or_default();
        let codec = container::codec(&id, None);
        if uint(0x83) != Some(0x11) || !container::text_codec(&codec) {
            continue;
        }
        if let (Some(number), Some(encoding)) = (uint(0xD7), container::encoding(entry)) {
            texts.push(Text {
                index,
                number,
                codec,
                encoding,
                cues: vec![],
            })
        }
    }
    if texts.is_empty() {
        return Some(vec![]);
    }
    let ms = |t: i128| {
        let ns = t.max(0).saturating_mul(i128::from(scale));
        (ns / 1_000_000).min(i128::from(u64::MAX)) as u64
    };
    // Walk elements from the segment start. Enter clusters, so a cluster of
    // unknown size needs no special case, and skip everything else by size.
    let (mut pos, mut cluster, mut used) = (head.seg, 0, 0);
    while pos < head.end && used < BUDGET {
        let Some((id, body, size)) = container::vint_head(f, pos) else {
            break;
        };
        match (id, size) {
            (0x1F43B675, _) => {
                (pos, cluster) = (body, 0);
                continue;
            }
            (0xE7, Some(n)) => cluster = read(f, body, n.min(8)).map_or(0, |b| be(&b)),
            (0xA3, Some(n)) => used += block(f, body, n, None, &mut texts, cluster, ms),
            (0xA0, Some(n)) => {
                let (mut found, mut duration, mut at) = (None, None, body);
                while at < body.saturating_add(n) {
                    let Some((id, child, Some(size))) = container::vint_head(f, at) else {
                        break;
                    };
                    match id {
                        0xA1 => found = Some((child, size)),
                        0x9B => duration = read(f, child, size.min(8)).map(|b| be(&b)),
                        _ => {}
                    }
                    at = child.saturating_add(size);
                }
                if let Some((child, size)) = found {
                    used += block(f, child, size, duration, &mut texts, cluster, ms)
                }
            }
            _ => {}
        }
        let Some(next) = size.and_then(|n| body.checked_add(n)) else {
            break;
        };
        pos = next;
    }
    Some(texts.into_iter().map(|t| (t.index, t.cues)).collect())
}
// Add one block to its text track. Return the budget it used.
fn block(
    f: &File,
    from: u64,
    len: u64,
    duration: Option<u64>,
    texts: &mut [Text],
    cluster: u64,
    ms: impl Fn(i128) -> u64,
) -> usize {
    let Some(head) = read(f, from, len.min(12)) else {
        return 0;
    };
    let Some((track, n)) = vint(&head, false) else {
        return 0;
    };
    let Some(t) = texts.iter_mut().find(|t| t.number == track) else {
        return 0;
    };
    // Subtitle frames are never laced.
    let (Some(rel), Some(0)) = (at(&head, n, 2), head.get(n + 2).map(|f| f & 0x06)) else {
        return 0;
    };
    let Some(frame) = read(f, from, len).and_then(|b| decode(&t.encoding, b.get(n + 3..)?)) else {
        return 0;
    };
    let text = cue_text(&t.codec, &String::from_utf8_lossy(&frame));
    if text.is_empty() {
        return 0;
    }
    let start = i128::from(cluster) + i128::from(rel as u16 as i16);
    let cost = text.len() + CUE_COST;
    t.cues.push(Cue {
        start: ms(start),
        end: duration.map(|d| ms(start + i128::from(d))),
        text,
    });
    cost
}
fn decode(encoding: &Encoding, data: &[u8]) -> Option<Vec<u8>> {
    match encoding {
        Encoding::Plain => Some(data.to_vec()),
        Encoding::Strip(head) => Some([head, data].concat()),
        Encoding::Zlib => {
            let mut out = vec![];
            flate2::read::ZlibDecoder::new(data)
                .take(LIMIT)
                .read_to_end(&mut out)
                .ok()?;
            Some(out)
        }
    }
}

fn mp4(f: &File, len: u64) -> Option<Vec<(usize, Vec<Cue>)>> {
    let (_, start, end) = boxes(f, 0, len).find(|b| &b.0 == b"moov")?;
    // Edit list gaps are in the movie time scale.
    let movie = find(f, start, end, &[b"mvhd"])
        .and_then(|(m, _)| read(f, m, 24))
        .and_then(|b| at(&b, if b.first() == Some(&1) { 20 } else { 12 }, 4))
        .unwrap_or(0);
    let mut used = 0;
    let mut out = vec![];
    // Recognized tracks in order, as the header reader lists them.
    let tracks = boxes(f, start, end)
        .filter(|b| &b.0 == b"trak")
        .filter_map(|(_, a, b)| Some((container::track(f, a, b)?, a, b)));
    for (index, (stream, a, b)) in tracks.enumerate() {
        if stream["Type"] == "Subtitle" && stream["IsTextSubtitleStream"] == true {
            out.extend(samples(f, a, b, movie, &mut used).map(|cues| (index, cues)));
        }
    }
    Some(out)
}
fn samples(f: &File, a: u64, b: u64, movie: u64, used: &mut usize) -> Option<Vec<Cue>> {
    let (m, n) = find(f, a, b, &[b"mdia"])?;
    let (h, _) = find(f, m, n, &[b"mdhd"])?;
    let head = read(f, h, 24)?;
    let scale = at(&head, if head[0] == 1 { 20 } else { 12 }, 4).filter(|s| *s > 0)?;
    let (s, e) = find(f, m, n, &[b"minf", b"stbl"])?;
    let table = |name: &[u8; 4]| find(f, s, e, &[name]).and_then(|(x, y)| read(f, x, y - x));
    let wvtt = table(b"stsd")?.get(12..16)? == b"wvtt";
    // Empty edits delay the track. The first media edit skips its start.
    let shift = find(f, a, b, &[b"edts", b"elst"])
        .and_then(|(x, y)| read(f, x, y - x))
        .map_or(0, |elst| {
            let w = if elst.first() == Some(&1) { 8 } else { 4 };
            let mut shift = 0i128;
            for k in 0..at(&elst, 4, 4).unwrap_or(0).min(64) as usize {
                let base = 8 + k * (2 * w + 4);
                let (Some(d), Some(t)) = (at(&elst, base, w), at(&elst, base + w, w)) else {
                    break;
                };
                let t = if w == 8 {
                    i128::from(t as i64)
                } else {
                    i128::from(t as u32 as i32)
                };
                if t != -1 {
                    shift -= t;
                    break;
                }
                if movie > 0 {
                    shift += i128::from(d) * i128::from(scale) / i128::from(movie)
                }
            }
            shift
        });
    let ms = |t: i128| ((t + shift).max(0) * 1000 / i128::from(scale)).min(u64::MAX.into()) as u64;
    // Sample times and durations.
    let stts = table(b"stts")?;
    let mut times = vec![];
    let mut t = 0u64;
    for k in 0..at(&stts, 4, 4)? as usize {
        let (count, delta) = (at(&stts, 8 + k * 8, 4)?, at(&stts, 12 + k * 8, 4)?);
        for _ in 0..count.min(SAMPLES - times.len() as u64) {
            times.push((t, delta));
            t = t.saturating_add(delta);
        }
    }
    let stsz = table(b"stsz")?;
    let fixed = at(&stsz, 4, 4)?;
    let count = (at(&stsz, 8, 4)? as usize).min(times.len());
    let size = |i: usize| match fixed {
        0 => at(&stsz, 12 + i * 4, 4),
        n => Some(n),
    };
    let (offsets, wide) = match table(b"stco") {
        Some(t) => (t, false),
        None => (table(b"co64")?, true),
    };
    let chunks = at(&offsets, 4, 4)? as usize;
    let chunk = |c: usize| match wide {
        true => at(&offsets, 8 + c * 8, 8),
        false => at(&offsets, 8 + c * 4, 4),
    };
    let stsc = table(b"stsc")?;
    let runs = at(&stsc, 4, 4)? as usize;
    let mut cues = vec![];
    let mut i = 0;
    'runs: for r in 0..runs {
        let first = at(&stsc, 8 + r * 12, 4)? as usize;
        let per = at(&stsc, 12 + r * 12, 4)?;
        let last = match r + 1 < runs {
            true => at(&stsc, 8 + (r + 1) * 12, 4)? as usize,
            false => chunks + 1,
        };
        for c in first..last {
            let mut offset = chunk(c.checked_sub(1)?)?;
            for _ in 0..per {
                if i >= count || *used >= BUDGET {
                    break 'runs;
                }
                let n = size(i)?;
                let (t, d) = times[i];
                let raw = read(f, offset, n).unwrap_or_default();
                let text = if wvtt { vttc(&raw) } else { tx3g(&raw) };
                let text = cue_text(if wvtt { "webvtt" } else { "mov_text" }, &text);
                if !text.is_empty() {
                    *used += text.len() + CUE_COST;
                    let start = i128::from(t);
                    cues.push(Cue {
                        start: ms(start),
                        end: Some(ms(start + i128::from(d))),
                        text,
                    })
                }
                offset = offset.saturating_add(n);
                i += 1;
            }
        }
    }
    Some(cues)
}
// A 3GPP timed text sample: a 16-bit length, then UTF-8 or BOM-marked UTF-16 text.
fn tx3g(b: &[u8]) -> String {
    let n = at(b, 0, 2).unwrap_or(0) as usize;
    let text = b.get(2..2 + n).unwrap_or_default();
    match text.strip_prefix(&[0xFE, 0xFF]) {
        Some(wide) => String::from_utf16_lossy(
            &wide
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect::<Vec<_>>(),
        ),
        None => String::from_utf8_lossy(text).into(),
    }
}
// An ISO WebVTT sample: one payload box per cue box. Empty-cue boxes hold nothing.
fn vttc(mut b: &[u8]) -> String {
    let mut lines = vec![];
    while b.len() >= 8 {
        let size = (at(b, 0, 4).unwrap_or(0) as usize).clamp(8, b.len());
        if &b[4..8] == b"vttc"
            && let Some(payload) = children(&b[8..size], b"payl")
        {
            lines.push(String::from_utf8_lossy(payload).into_owned())
        }
        b = &b[size..];
    }
    lines.join("\n")
}

// Cue text as WebVTT: markup converted, no blank lines and no cue arrow.
fn cue_text(codec: &str, raw: &str) -> String {
    let raw = raw.trim_end_matches('\0');
    let text = match codec {
        "ass" => escape(&unass(raw.splitn(9, ',').nth(8).unwrap_or_default(), true)),
        "webvtt" => raw.replace("-->", "->"),
        _ => escape(&unass(raw, false)),
    };
    text.lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
// ASS dialogue text to plain text. Turn \i, \b and \u into tags, drop other
// overrides and vector drawings, and turn \N, \n and \h into breaks and
// spaces. With `all` false, keep a brace block unless it starts with a
// backslash, as SubRip text may hold {\an8}.
fn unass(text: &str, all: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut rest, mut drawing, mut open) = (text, false, [false; 3]);
    while let Some(c) = rest.chars().next() {
        if c == '{'
            && let Some(close) = rest.find('}')
            && (all || rest[1..].starts_with('\\'))
        {
            for t in rest[1..close].split('\\') {
                let Some((name, n)) = t
                    .split_at_checked(1)
                    .and_then(|(name, n)| Some((name, n.trim().parse::<u32>().ok()?)))
                else {
                    continue;
                };
                // \p1 and up switch to drawing commands, \p0 back to text.
                if name == "p" {
                    drawing = n > 0
                }
                if let Some(k) = ["i", "b", "u"].iter().position(|x| *x == name)
                    && open[k] != (n > 0)
                {
                    open[k] = n > 0;
                    out += &format!("<{}{name}>", if n > 0 { "" } else { "/" });
                }
            }
            rest = &rest[close + 1..];
            continue;
        }
        let (put, skip) = match rest.get(..2) {
            Some("\\N" | "\\n") if all => (Some('\n'), 2),
            Some("\\h") if all => (Some('\u{a0}'), 2),
            _ => (Some(c), c.len_utf8()),
        };
        if !drawing {
            out.extend(put)
        }
        rest = &rest[skip..];
    }
    for (k, name) in ["i", "b", "u"].iter().enumerate().rev() {
        if open[k] {
            out += &format!("</{name}>")
        }
    }
    out
}
// Keep <b>, <i> and <u>, drop other tags such as <font>, escape the rest.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let close = rest.find('>').filter(|close| {
            c == '<'
                && rest[1..*close]
                    .trim_start_matches('/')
                    .starts_with(|c: char| c.is_ascii_alphabetic())
        });
        if let Some(close) = close {
            let tag = rest[1..close].trim().to_ascii_lowercase();
            if matches!(tag.as_str(), "b" | "i" | "u" | "/b" | "/i" | "/u") {
                out += &format!("<{tag}>")
            }
            rest = &rest[close + 1..];
            continue;
        }
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            _ => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn vtt(mut cues: Vec<Cue>) -> String {
    cues.sort_by_key(|c| c.start);
    let mut out = String::from("WEBVTT\n");
    for (i, c) in cues.iter().enumerate() {
        // Without a duration, show until the next cue, at most LINGER.
        let next = cues[i + 1..].iter().map(|n| n.start).find(|s| *s > c.start);
        let end = c
            .end
            .filter(|e| *e > c.start)
            .unwrap_or_else(|| next.unwrap_or(u64::MAX).min(c.start.saturating_add(LINGER)));
        out += &format!("\n{} --> {}\n{}\n", stamp(c.start), stamp(end), c.text);
    }
    out
}
fn stamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
#[cfg(test)]
mod tests {
    use super::{Cue, cue_text, tx3g, vtt};
    #[test]
    fn cue_markup_becomes_safe_webvtt() {
        for (codec, raw, want) in [
            ("subrip", "{\\an8}Top", "Top"),
            (
                "subrip",
                "{not a tag} a < b > c",
                "{not a tag} a &lt; b &gt; c",
            ),
            (
                "subrip",
                "<I>Up</I> <font face=\"x\">f</font>",
                "<i>Up</i> f",
            ),
            ("subrip", "a\r\n\r\n\r\nb\0", "a\nb"),
            (
                "ass",
                "0,0,D,,0,0,0,,{\\b1}Open\\hend",
                "<b>Open\u{a0}end</b>",
            ),
            (
                "ass",
                "0,0,D,,0,0,0,,{comment}x{\\i1\\b1}y{\\i0}",
                "x<i><b>y</i></b>",
            ),
            ("ass", "0,0,D,,0,0,0,,{\\p2}m 1 1{\\p0}", ""),
            (
                "webvtt",
                "<v Bob>Hi</v>\n\nA --> B",
                "<v Bob>Hi</v>\nA -> B",
            ),
        ] {
            assert_eq!(cue_text(codec, raw), want, "{codec} {raw:?}");
        }
        assert_eq!(tx3g(&[0, 3, b'a', b'b', b'c', 0, 0]), "abc");
        assert_eq!(tx3g(&[0, 9, b'a']), "");
    }
    #[test]
    fn cues_sort_and_end_without_a_duration() {
        let cue = |start, end, text: &str| Cue {
            start,
            end,
            text: text.into(),
        };
        let out = vtt(vec![
            cue(3_723_004, None, "last"),
            cue(1_000, None, "first"),
            cue(2_000, Some(2_000), "zero"),
        ]);
        assert_eq!(
            out,
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nfirst\n\n00:00:02.000 --> 00:00:07.000\nzero\n\n01:02:03.004 --> 01:02:08.004\nlast\n"
        );
    }
}
