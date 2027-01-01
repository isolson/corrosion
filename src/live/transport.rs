// MPEG-TS program validation and clock continuity for the shared tuner.
use super::*;
use crc::{CRC_32_MPEG_2, Crc};

pub const SIZE: usize = 188;
pub type Packet = [u8; SIZE];
const CRC: Crc<u32> = Crc::<u32>::new(&CRC_32_MPEG_2);
fn pid(p: &[u8]) -> u16 {
    u16::from_be_bytes([p[0] & 31, p[1]])
}
fn offset(p: &Packet) -> usize {
    if p[3] & 0x20 == 0 {
        4
    } else {
        5 + p[4] as usize
    }
}
fn payload(p: &Packet) -> Result<&[u8]> {
    if p[0] != 0x47 || p[1] & 0x80 != 0 || p[3] & 0xc0 != 0 || p[3] & 0x30 == 0 || offset(p) > SIZE
    {
        return Err(UP);
    }
    if p[3] & 0x10 == 0 {
        return Ok(&[]);
    }
    p.get(offset(p)..).ok_or(UP)
}
// PSI tables must fit in the packet and be current with a valid MPEG-2 CRC.
fn section(data: &[u8], table: u8) -> Option<&[u8]> {
    let s = data.get(1 + *data.first()? as usize..)?;
    if s.len() < 8 || s[0] != table || s[1] & 0xf0 != 0xb0 || s[5] & 1 == 0 {
        return None;
    }
    let len = 3 + ((s[1] as usize & 15) << 8) + s[2] as usize;
    let s = s.get(..len)?;
    if len < 12 || CRC.checksum(s) != 0 {
        return None;
    }
    Some(&s[..len - 4])
}
fn pat(data: &[u8]) -> Option<(u16, u16)> {
    let s = section(data, 0)?;
    let (entries, tail) = s[8..].as_chunks::<4>();
    if !tail.is_empty() {
        return None;
    }
    for e in entries {
        let program = u16::from_be_bytes([e[0], e[1]]);
        let p = pid(&e[2..]);
        if program != 0 && (16..8191).contains(&p) {
            return Some((program, p));
        }
    }
    None
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Tracks {
    pub(super) video: u16,
    kind: u8,
    audio: Vec<(u16, &'static str)>,
}
impl Tracks {
    pub fn streams(&self) -> Vec<V> {
        let codec = match self.kind {
            0x1b => "h264",
            0x24 => "hevc",
            _ => "mpeg2video",
        };
        let mut out = vec![json!({
            "Type":"Video","Index":0,"Codec":codec,"Pid":self.video,
            "IsInterlaced":false,"IsDefault":true,"IsForced":false,"IsHearingImpaired":false,
            "IsExternal":false,"IsTextSubtitleStream":false,"SupportsExternalStream":false
        })];
        for (i, (pid, codec)) in self.audio.iter().enumerate() {
            out.push(json!({
                "Type":"Audio","Index":i+1,"Codec":codec,"Pid":pid,
                "IsInterlaced":false,"IsDefault":i==0,"IsForced":false,"IsHearingImpaired":false,
                "IsExternal":false,"IsTextSubtitleStream":false,"SupportsExternalStream":false
            }));
        }
        out
    }
}
fn pmt(data: &[u8], program: u16, table_pid: u16) -> Option<Tracks> {
    let s = section(data, 2)?;
    if s.len() < 12 || u16::from_be_bytes([s[3], s[4]]) != program {
        return None;
    }
    let length = |p: &[u8]| ((p[0] as usize & 15) << 8) + p[1] as usize;
    let mut es = s.get(12 + length(&s[10..])..)?;
    let mut tracks = Tracks::default();
    let mut seen = std::collections::HashSet::new();
    while !es.is_empty() {
        if es.len() < 5 {
            return None;
        }
        let p = pid(&es[1..]);
        if !(16..8191).contains(&p) || p == table_pid || !seen.insert(p) {
            return None;
        }
        let codec = match es[0] {
            0x1b | 0x24 | 2 if tracks.video == 0 => {
                tracks.video = p;
                tracks.kind = es[0];
                None
            }
            0x0f | 0x11 => Some("aac"),
            3 | 4 => Some("mp3"),
            0x81 => Some("ac3"),
            0x87 => Some("eac3"),
            _ => None,
        };
        if let Some(codec) = codec {
            tracks.audio.push((p, codec))
        }
        es = es.get(5 + length(&es[3..])..)?;
    }
    (tracks.video != 0).then_some(tracks)
}
// A join point: the start of a video PES whose first picture is a keyframe.
// `tables` holds the latest valid PAT and PMT packets to put before it.
pub struct Join {
    pub at: usize,
    pub tracks: Tracks,
    pub pts: Option<u64>,
    pub tables: Vec<u8>,
}
#[derive(Default)]
pub struct Scanner {
    pat: Option<(Packet, (u16, u16))>,
    pmt: Option<(Packet, Tracks)>,
    pes: Vec<u8>,
    in_video: bool,
    video_at: usize,
    pts: Option<u64>,
}
impl Scanner {
    // Keep the latest valid PAT and PMT, so every keyframe is a join point even
    // when the muxer does not send the tables right before it.
    pub fn feed(&mut self, p: &Packet, pos: usize) -> Result<Option<Join>> {
        let bytes = payload(p)?;
        let start = p[1] & 0x40 != 0;
        let stream = pid(&p[1..]);
        if start && stream == 0 {
            if let Some(program) = pat(bytes) {
                if self.pat.as_ref().map(|x| x.1) != Some(program) {
                    self.pmt = None;
                }
                self.pat = Some((*p, program));
            }
            return Ok(None);
        }
        let Some((_, (program, table))) = self.pat else {
            return Ok(None);
        };
        if start && stream == table {
            if let Some(tracks) = pmt(bytes, program, table) {
                self.pmt = Some((*p, tracks));
            }
            return Ok(None);
        }
        let Some((_, tracks)) = &self.pmt else {
            return Ok(None);
        };
        let (video, kind) = (tracks.video, tracks.kind);
        if stream != video || bytes.is_empty() {
            return Ok(None);
        }
        let es = if start {
            self.in_video = false;
            self.pes.clear();
            if bytes.len() < 9
                || !bytes.starts_with(&[0, 0, 1])
                || !(0xe0..=0xef).contains(&bytes[3])
            {
                return Ok(None);
            }
            self.in_video = true;
            self.video_at = pos;
            self.pts = (bytes[7] & 0x80 != 0 && bytes.len() >= 14).then(|| timestamp(&bytes[9..]));
            bytes.get(9 + bytes[8] as usize..).ok_or(UP)?
        } else if self.in_video {
            bytes
        } else {
            return Ok(None);
        };
        if self.pes.len() > 128 * 1024 {
            self.in_video = false;
            return Ok(None);
        }
        let from = self.pes.len().saturating_sub(5);
        self.pes.extend_from_slice(es);
        for nal in self.pes[from..].windows(6) {
            if nal[..3] != [0, 0, 1] {
                continue;
            }
            let key = match kind {
                0x1b => match nal[3] & 31 {
                    5 => true,
                    1..=4 => false,
                    _ => continue,
                },
                0x24 => match (nal[3] >> 1) & 63 {
                    16..=21 => true,
                    0..=31 => false,
                    _ => continue,
                },
                2 if nal[3] == 0 => nal[5] & 0x38 == 8,
                _ => continue,
            };
            // Decide once per picture.
            self.in_video = false;
            if key && let (Some((pat, _)), Some((pmt, tracks))) = (&self.pat, &self.pmt) {
                return Ok(Some(Join {
                    at: self.video_at,
                    tracks: tracks.clone(),
                    pts: self.pts,
                    tables: [&pat[..], &pmt[..]].concat(),
                }));
            }
            break;
        }
        Ok(None)
    }
}
// The first join point of a segment: its offset, tracks and tables to put first.
pub fn inspect(data: &[u8]) -> Result<(usize, Tracks, Vec<u8>)> {
    let (packets, tail) = data.as_chunks::<SIZE>();
    if !tail.is_empty() {
        return Err(UP);
    }
    // Validate every packet, not only those before the join point.
    let mut scanner = Scanner::default();
    let mut first = None;
    for (i, p) in packets.iter().enumerate() {
        let join = scanner.feed(p, i * SIZE)?;
        if first.is_none() {
            first = join
        }
    }
    first.map(|j| (j.at, j.tracks, j.tables)).ok_or(UP)
}
// Audio packets muxed ahead of the first video keyframe in a clean HLS segment.
// Skipped if non-keyframe video preceded `start` (mid-GOP join), or before a PID's first PUSI.
pub fn leading_audio(prefix: &[u8], tracks: &Tracks) -> Vec<u8> {
    let packets = prefix.as_chunks::<SIZE>().0;
    if tracks.audio.is_empty() || packets.iter().any(|p| pid(&p[1..]) == tracks.video) {
        return vec![];
    }
    let mut started = Vec::with_capacity(tracks.audio.len());
    let mut out = vec![];
    for p in packets {
        let stream = pid(&p[1..]);
        if !tracks.audio.iter().any(|(a, _)| *a == stream) {
            continue;
        }
        if p[1] & 0x40 != 0 && !started.contains(&stream) {
            started.push(stream);
        }
        if started.contains(&stream) {
            out.extend_from_slice(p);
        }
    }
    out
}
// Partition packets between a video IDR PES start (`cut`) and the packet that
// confirmed the IDR NAL. Leading PUSI=0 continuation packets of non-video PIDs
// stay with the closing segment so multi-packet audio PES units are never split.
// Append new packets after the tables in next. Compact continuations in place
// and return the number of bytes to retain at the start of tail.
pub fn split_tail(tail: &mut [u8], video: u16, next: &mut Vec<u8>) -> usize {
    let mut kept = 0;
    let mut started = vec![];
    let (packets, _) = tail.as_chunks_mut::<SIZE>();
    for i in 0..packets.len() {
        let p = &packets[i];
        let stream = pid(&p[1..]);
        if stream != video && stream != 8191 && !started.contains(&stream) {
            if p[1] & 0x40 == 0 {
                if i != kept {
                    packets[kept] = packets[i];
                }
                kept += 1;
                continue;
            }
            started.push(stream);
        }
        next.extend_from_slice(p);
    }
    kept * SIZE
}
// Seconds between two 90 kHz timestamps, across a 33-bit wrap.
pub fn seconds(from: u64, to: u64) -> f64 {
    (to.wrapping_sub(from) & MASK) as f64 / 90_000.
}

const MASK: u64 = (1 << 33) - 1;
fn timestamp(v: &[u8]) -> u64 {
    ((v[0] as u64 & 14) << 29)
        | ((v[1] as u64) << 22)
        | ((v[2] as u64 & 254) << 14)
        | ((v[3] as u64) << 7)
        | (v[4] as u64 >> 1)
}
fn pes_offset(p: &Packet) -> Option<usize> {
    let i = offset(p);
    (p[1] & 64 != 0
        && p[3] & 16 != 0
        && i + 14 <= SIZE
        && p[i..i + 3] == [0, 0, 1]
        && p[i + 7] & 128 != 0
        && p[i + 8] >= 5)
        .then_some(i)
}
#[derive(Default)]
pub struct Continuity {
    cc: Vec<(u16, u8)>,
    next_pts: Option<u64>,
    shift: u64,
}
impl Continuity {
    pub fn apply(&mut self, data: &mut [u8], tracks: &Tracks, reset: bool, duration: f64) {
        let packets = data.as_chunks_mut::<SIZE>().0;
        let first = packets
            .iter()
            .filter(|p| pid(&p[1..]) == tracks.video)
            .find_map(|p| pes_offset(p).map(|i| timestamp(&p[i + 9..])));
        if let Some(start) = first {
            if reset && let Some(next) = self.next_pts {
                self.shift = next.wrapping_sub(start) & MASK
            }
            self.next_pts = Some((start + self.shift + (duration * 90_000.) as u64) & MASK);
        }
        for p in packets {
            let stream = pid(&p[1..]);
            if stream == 8191 {
                continue;
            }
            let cc = if let Some((_, v)) = self.cc.iter_mut().find(|(id, _)| *id == stream) {
                *v = (*v + u8::from(p[3] & 16 != 0)) & 15;
                *v
            } else {
                let v = p[3] & 15;
                self.cc.push((stream, v));
                v
            };
            p[3] = (p[3] & 0xf0) | cc;
            if self.shift == 0 {
                continue;
            }
            if p[3] & 32 != 0 && p[4] >= 7 && p[5] & 16 != 0 {
                let base = ((u32::from_be_bytes(p[6..10].try_into().unwrap()) as u64) << 1)
                    | (p[10] as u64 >> 7);
                let n = (base + self.shift) & MASK;
                p[6..10].copy_from_slice(&((n >> 1) as u32).to_be_bytes());
                p[10] = (p[10] & 127) | ((n as u8) << 7);
            }
            if let Some(i) = pes_offset(p) {
                let count = if p[i + 7] & 64 != 0 && p[i + 8] >= 10 && i + 19 <= SIZE {
                    2
                } else {
                    1
                };
                for j in 0..count {
                    let v = &mut p[i + 9 + j * 5..];
                    let n = (timestamp(v) + self.shift) & MASK;
                    v[0] = (v[0] & 0xf1) | ((n >> 29) as u8 & 14);
                    v[1] = (n >> 22) as u8;
                    v[2] = (n >> 14) as u8 | 1;
                    v[3] = (n >> 7) as u8;
                    v[4] = (n << 1) as u8 | 1;
                }
            }
        }
    }
}
