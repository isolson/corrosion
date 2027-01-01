use super::*;
use transport::{Continuity, SIZE, Scanner, Tracks};
// Reconnect backoff: 250 ms, then 500 ms, 1 s and 2 s while no media arrives.
const RETRY: Duration = Duration::from_millis(250);
const MAX_RETRY: Duration = Duration::from_secs(2);
const MAX_HLS_SECONDS: u64 = 120;
// Never poll an upstream HLS playlist more often than this.
const MIN_POLL: Duration = Duration::from_secs(1);
const MAX: usize = 8 * 1024 * 1024;
// Bytes and segments kept in one channel's window.
const MAX_RING: usize = 48 * 1024 * 1024;
const MAX_SEGMENTS: usize = 32;
// Recently evicted segments kept fetchable briefly so a player requesting the
// oldest URI from a just-fetched playlist never gets a race-condition 404.
const MAX_RETAINED: usize = 4;
// Do not cut a TS segment shorter than this; all-intra or frequent-IDR feeds
// would flood the playlist. With MAX_SEGMENTS it still covers 3 × 5 s targets.
const MIN_CUT: Duration = Duration::from_millis(500);
type Sink = watch::Sender<Ring>;

struct Output {
    tx: Sink,
    clock: Continuity,
    reset: bool,
    published: u64,
    // Cache last published tracks so unchanged segments skip rebuilding JSON streams.
    last_tracks: Option<Tracks>,
    // Fingerprint the joined provider bytes before rewriting counters and PTS.
    // This history and the terminal deadline survive playlist and connection resets.
    payloads: VecDeque<[u8; 32]>,
    last_media: Option<(Instant, Duration)>,
}
impl Output {
    fn new(tx: Sink) -> Self {
        Self {
            tx,
            clock: Continuity::default(),
            reset: false,
            published: 0,
            last_tracks: None,
            payloads: VecDeque::new(),
            last_media: None,
        }
    }
    fn frozen(&self) -> bool {
        self.last_media
            .is_some_and(|(at, limit)| at.elapsed() >= limit)
    }
    fn publish(
        &mut self,
        mut data: Vec<u8>,
        tracks: Tracks,
        duration: f64,
        ceiling: u64,
    ) -> Result<()> {
        // RFC 8216 section 6.2.1 fixes the target for the whole playlist,
        // including across upstream reconnects. Never publish an overlong segment.
        let target = self.tx.borrow().target.unwrap_or(ceiling);
        if duration.round() > target as f64 {
            return Err(UP);
        }
        self.clock.apply(&mut data, &tracks, self.reset, duration);
        let discontinuity = std::mem::take(&mut self.reset);
        self.published += 1;
        let streams = if self.last_tracks.as_ref() != Some(&tracks) {
            let s = tracks.streams();
            self.last_tracks = Some(tracks);
            Some(s)
        } else {
            None
        };
        self.tx.send_modify(|r| {
            let seq = r.segments.back().map_or(0, |last| last.seq + 1);
            r.target.get_or_insert(target);
            if let Some(streams) = streams {
                r.streams = streams;
            }
            // A playlist can arrive in a burst. Advance by media time, never
            // by download time, including across evictions and reconnects.
            let start = r.segments.back().map_or_else(
                || Utc::now() - Duration::from_secs_f64(duration),
                |s| s.start + Duration::from_secs_f64(s.duration),
            );
            r.segments.push_back(Segment {
                start,
                data: data.into(),
                seq,
                duration,
                discontinuity,
            });
            // RFC 8216 section 6.2.2: keep at least three target durations,
            // so Apple and Roku players can hold back. Bound memory by bytes.
            let keep = 3. * target as f64;
            let mut total: f64 = r.segments.iter().map(|s| s.duration).sum();
            let mut bytes: usize = r.segments.iter().map(|s| s.data.len()).sum();
            let mut retained_bytes: usize = r.retained.iter().map(|s| s.data.len()).sum();
            while r.segments.len() > 1 {
                let front = &r.segments[0];
                if total - front.duration < keep
                    && bytes <= MAX_RING
                    && r.segments.len() <= MAX_SEGMENTS
                {
                    break;
                }
                total -= front.duration;
                bytes -= front.data.len();
                let evicted = r.segments.pop_front().unwrap();
                if evicted.discontinuity {
                    r.skipped_discontinuities += 1
                }
                retained_bytes += evicted.data.len();
                r.retained.push_back(evicted);
            }
            while r.retained.len() > MAX_RETAINED
                || (!r.retained.is_empty() && bytes + retained_bytes > MAX_RING)
            {
                retained_bytes -= r.retained.pop_front().unwrap().data.len();
            }
            r.update_playout(Instant::now(), start + Duration::from_secs_f64(duration));
        });
        Ok(())
    }
}
// Segment length from keyframe PTS. Use arrival time when PTS is missing, goes
// backwards, or jumps past the target (ad splice, encoder restart).
fn length(from: Option<u64>, to: Option<u64>, elapsed: f64, target: u64) -> f64 {
    from.zip(to)
        .map(|(a, b)| transport::seconds(a, b))
        .filter(|d| *d > 0. && d.round() <= target as f64)
        .unwrap_or(elapsed)
}
async fn ts(
    mut res: reqwest::Response,
    mut chunk: Bytes,
    out: &mut Output,
    deadline: Duration,
    start: Duration,
) -> Result<()> {
    let target = deadline.as_secs_f64().ceil() as u64;
    // A cut must still come before the deadline.
    let min_cut = MIN_CUT.min(deadline / 2).as_secs_f64();
    let mut scanner = Scanner::default();
    let mut segment = vec![];
    let mut buf = vec![];
    // Tracks and keyframe PTS of the segment being built.
    let mut open: Option<(Tracks, Option<u64>)> = None;
    let mut started = Instant::now();
    let mut pos = 0;
    // `segment[extra..]` starts at stream offset `base`; the first `extra`
    // bytes are the PAT and PMT put before the keyframe.
    let mut base = 0;
    let mut extra = 0;
    let mut seg_cap = 0usize;
    loop {
        buf.extend_from_slice(&chunk);
        for p in buf.as_chunks::<SIZE>().0 {
            let elapsed = started.elapsed().as_secs_f64();
            if let Some(join) = scanner.feed(p, pos)?
                // Keep the open segment until it is long enough.
                && open.as_ref().is_none_or(|(_, pts)| {
                    length(*pts, join.pts, elapsed, target) >= min_cut
                })
            {
                let cut = extra + join.at - base;
                let tail = &mut segment[cut..];
                let mut next = Vec::with_capacity((join.tables.len() + tail.len()).max(seg_cap));
                next.extend_from_slice(&join.tables);
                let kept = transport::split_tail(tail, join.tracks.video, &mut next);
                segment.truncate(cut + kept);
                if let Some((tracks, pts)) = open.take() {
                    seg_cap = segment.len().min(MAX);
                    let duration = length(pts, join.pts, elapsed, target);
                    out.publish(
                        std::mem::replace(&mut segment, next),
                        tracks,
                        duration,
                        target,
                    )?;
                    out.last_media = Some((Instant::now(), deadline * 3 + RETRY * 2));
                } else {
                    segment = next;
                }
                open = Some((join.tracks, join.pts));
                extra = segment.len();
                base = pos;
                started = Instant::now();
            }
            if segment.len() + SIZE > MAX {
                return Err(UP);
            }
            segment.extend_from_slice(p);
            pos += SIZE;
        }
        buf.drain(..buf.len() / SIZE * SIZE);
        // A transport sending null packets forever has made no playable progress.
        // Once playing, allow extra keyframe headroom for GOP jitter while still
        // bounding each chunk wait by `deadline`.
        let keyframe_limit = if open.is_some() {
            deadline + deadline / 2
        } else {
            start
        };
        let remaining = keyframe_limit.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(DEAD);
        }
        match tokio::time::timeout(remaining.min(deadline), res.chunk()).await {
            Ok(Ok(Some(next))) => chunk = next,
            result => {
                if let Some((tracks, _)) = open
                    && !segment.is_empty()
                {
                    out.publish(
                        segment,
                        tracks,
                        started.elapsed().as_secs_f64().clamp(1., target as f64),
                        target,
                    )?;
                    out.last_media = Some((Instant::now(), deadline * 3 + RETRY * 2));
                }
                return Err(if result.is_err() { DEAD } else { UP });
            }
        }
    }
}

// Fetch a playlist or segment, retrying one transient error once media is flowing.
async fn fetch(provider: &Provider, url: Url, max: usize, retry: bool) -> Result<(Url, Vec<u8>)> {
    for attempt in 0..=usize::from(retry) {
        let res = async {
            let res = provider.open(url.clone()).await?;
            let final_url = res.url().clone();
            let bytes = provider.bytes(res, max).await?;
            Ok((final_url, bytes))
        }
        .await;
        match res {
            Ok(v) => return Ok(v),
            Err(_) if attempt == 0 && retry => tokio::time::sleep(RETRY).await,
            Err(e) => return Err(e),
        }
    }
    Err(UP)
}

// `poll` is the playlist URL to reload. `base` is where the last response came
// from after redirects; relative URIs resolve against it.
async fn hls(
    provider: &Provider,
    mut poll: Url,
    mut base: Url,
    mut manifest: String,
    out: &mut Output,
) -> Result<()> {
    // Sequence numbers and URI history belong to one upstream connection.
    // Local numbering belongs to the hub, which survives a restart.
    let mut previous_base = None;
    let mut last = None;
    let mut recent = VecDeque::new();
    let mut depth = 0;
    let mut progress = Instant::now();
    let mut limit = provider.deadline;
    let mut poll_started = Instant::now();
    loop {
        if out.frozen() {
            return Err(DEAD);
        }
        if !manifest.trim_start().starts_with("#EXTM3U") || manifest.contains("#EXT-X-KEY:") {
            return Err(UP);
        }
        let mut target = MAX_HLS_SECONDS;
        let mut duration = None;
        // A master playlist: take the variant with the highest BANDWIDTH.
        let mut master = false;
        let mut bandwidth = None;
        let mut best: Option<(u64, Url)> = None;
        let mut entries = vec![];
        let mut sequence = None;
        let mut discontinuity = false;
        for line in manifest.lines().map(str::trim) {
            if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
                master = true;
                bandwidth = Some(
                    attrs
                        .split(',')
                        .find_map(|a| a.strip_prefix("BANDWIDTH="))
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0),
                )
            } else if let Some(v) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
                target = v
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or(UP)?
                    .min(MAX_HLS_SECONDS);
            } else if let Some(v) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
                sequence = Some(v.parse::<u64>().map_err(|_| UP)?)
            } else if line == "#EXT-X-DISCONTINUITY" {
                discontinuity = true
            } else if let Some(v) = line.strip_prefix("#EXTINF:") {
                duration = v
                    .split(',')
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|v| v.is_finite() && *v > 0. && *v <= MAX_HLS_SECONDS as f64)
            } else if !line.starts_with('#') && !line.is_empty() {
                let url = base.join(line).map_err(|_| UP)?;
                if master {
                    if let Some(bw) = bandwidth.take()
                        && best.as_ref().is_none_or(|(b, _)| bw > *b)
                    {
                        best = Some((bw, url))
                    }
                    continue;
                }
                entries.push((url, duration.take().ok_or(UP)?, sequence, discontinuity));
                discontinuity = false;
                if let Some(n) = sequence {
                    sequence = Some(n.checked_add(1).ok_or(UP)?)
                }
            }
        }
        if master {
            depth += 1;
            if depth > 3 {
                return Err(UP);
            }
            poll = best.ok_or(UP)?.1;
        } else {
            if entries.is_empty() {
                return Err(UP);
            }
            let first = entries[0].2;
            if let Some(previous) = previous_base
                && (first < previous || (first.is_some() && previous.is_none()))
            {
                last = None;
                recent.clear();
                out.reset = true;
            }
            previous_base = Some(first);
            // Jump near the live edge on initial join or rollback, never drop unseen
            // segments while catching up on an active stream.
            let skip = if last.is_none() && recent.is_empty() {
                entries.len().saturating_sub(3)
            } else {
                0
            };
            for (url, dur, seq, cut) in entries.into_iter().skip(skip) {
                let key = hash(url.as_str());
                if let Some(n) = seq {
                    if last.is_some_and(|last| n <= last) {
                        continue;
                    }
                    if last.is_some_and(|last| last.checked_add(1) != Some(n)) {
                        out.reset = true;
                    }
                } else if recent.contains(&key) {
                    continue;
                }
                let (_, data) = fetch(provider, url, MAX, out.published > 0).await?;
                let (start, tracks, tables) = transport::inspect(&data)?;
                out.reset |= cut;
                last = seq;
                if recent.len() == 32 {
                    recent.pop_front();
                }
                recent.push_back(key);
                if out.frozen() {
                    return Err(DEAD);
                }
                let audio = transport::leading_audio(&data[..start], &tracks);
                let joined = [&tables[..], &audio[..], &data[start..]].concat();
                let digest: [u8; 32] = Sha256::digest(&joined).into();
                if out.payloads.contains(&digest) {
                    // Do not consume a pending discontinuity or advance either clock.
                    continue;
                }
                out.publish(joined, tracks, dur, target)?;
                if out.payloads.len() == 32 {
                    out.payloads.pop_front();
                }
                out.payloads.push_back(digest);
                progress = Instant::now();
                limit = provider.deadline.max(Duration::from_secs_f64(2. * dur));
                // Allow the initial stall and two full reconnect windows.
                out.last_media = Some((progress, limit * 3 + RETRY * 2));
            }
            if progress.elapsed() >= limit {
                return Err(DEAD);
            }
            // Reload at half the target duration, never faster than MIN_POLL,
            // paced from the start of the poll so downloads do not add drift.
            let interval = Duration::from_secs_f64(target as f64 / 2.)
                .max(MIN_POLL)
                .min(limit / 2);
            let wait = interval.saturating_sub(poll_started.elapsed());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        poll_started = Instant::now();
        let (final_url, body) =
            fetch(provider, poll.clone(), 1024 * 1024, out.published > 0).await?;
        base = final_url;
        manifest = String::from_utf8(body).map_err(|_| UP)?;
    }
}
// Bytes read to find packet sync in a live TS that starts mid-packet.
const SNIFF: usize = 4096;
// First offset where three packets in a row start with the sync byte.
fn sync(buf: &[u8]) -> Option<usize> {
    (0..SIZE).find(|&off| {
        buf.len() > off + 2 * SIZE && [0, SIZE, 2 * SIZE].iter().all(|i| buf[off + i] == 0x47)
    })
}
// A tuner may offer a sharper feed of the same channel: `Link: <url>; rel="alternate"`.
// Follow it only on the origin that served the stream.
fn alternate(headers: &reqwest::header::HeaderMap, base: &Url) -> Option<Url> {
    let link = headers.get("link")?.to_str().ok()?;
    link.split(',').find_map(|entry| {
        let (target, rest) = entry.trim().strip_prefix('<')?.split_once('>')?;
        let url = base.join(target).ok()?;
        (rest.contains("rel=\"alternate\"") && url.origin() == base.origin()).then_some(url)
    })
}
async fn once(provider: &Provider, url: Url, out: &mut Output) -> Result<()> {
    let mut res = provider.open(url.clone()).await?;
    let base = res.url().clone();
    let better = alternate(res.headers(), &base);
    out.tx.send_if_modified(|r| {
        let changed = r.better != better;
        r.better = better;
        changed
    });
    let mut next = async || {
        tokio::time::timeout(provider.deadline, res.chunk())
            .await
            .map_err(|_| DEAD)?
            .map_err(|e| if e.is_timeout() { DEAD } else { UP })
    };
    let first = next().await?.ok_or(UP)?;
    match first.first() {
        Some(b'#') => {
            let mut v = first.to_vec();
            if v.len() > 1024 * 1024 {
                return Err(UP);
            }
            v.extend(provider.bytes(res, 1024 * 1024 - v.len()).await?);
            hls(
                provider,
                url,
                base,
                String::from_utf8(v).map_err(|_| UP)?,
                out,
            )
            .await
        }
        // HTML or XML: a login or error page, never media.
        None | Some(b'<') => Err(UP),
        // A live TS can start mid-packet. Drop the bytes before the first
        // offset where three packets in a row are in sync.
        Some(_) => {
            let mut buf = first.to_vec();
            let off = loop {
                if let Some(off) = sync(&buf) {
                    break off;
                }
                if buf.len() >= SNIFF {
                    return Err(UP);
                }
                buf.extend_from_slice(&next().await?.ok_or(UP)?);
            };
            buf.drain(..off);
            ts(res, buf.into(), out, provider.deadline, provider.start).await
        }
    }
}
// Reconnect until no media has arrived for the terminal window. Back off while
// attempts publish nothing, so a dead channel does not hammer the provider.
pub(super) async fn run(provider: Provider, url: Url, tx: Sink) {
    let mut out = Output::new(tx);
    let mut wait = RETRY;
    loop {
        let published = out.published;
        let result = once(&provider, url.clone(), &mut out).await;
        if out.frozen() || out.tx.borrow().segments.is_empty() {
            let error = if out.frozen() {
                DEAD
            } else {
                result.err().unwrap_or(UP)
            };
            out.tx.send_modify(|r| r.error = Some(error));
            break;
        }
        if out.published != published {
            wait = RETRY;
        }
        out.reset = true;
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(MAX_RETRY);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playout_tracks_media_through_bursts_eviction_jitter_and_stalls() {
        let data = include_bytes!("../../tests/fixtures/blue.ts");
        let (_, tracks, _) = transport::inspect(data).unwrap();
        let (tx, rx) = watch::channel(Ring::default());
        let mut out = Output::new(tx);
        for i in 0..6 {
            out.reset = i == 4;
            out.publish(data.to_vec(), tracks.clone(), 2., 2).unwrap();
        }
        let mut ring = rx.borrow().clone();
        assert_eq!(ring.segments[0].seq, 3);
        let start = ring.segments[0].start;
        assert_eq!(ring.segments[2].start, start + Duration::from_secs(4));
        let now = Instant::now();
        let end = start + Duration::from_secs(6);
        ring.playout = None;
        ring.update_playout(now, end);
        let first = ring.position(now).unwrap();
        assert_eq!(first, start + Duration::from_millis(1400));
        let late = now + Duration::from_millis(2100);
        ring.update_playout(late, end + Duration::from_secs(2));
        assert_eq!(
            ring.position(late),
            Some(first + Duration::from_millis(2100))
        );
        let stalled = now + Duration::from_secs(12);
        ring.update_playout(stalled, end + Duration::from_secs(4));
        assert_eq!(ring.position(stalled), Some(first + Duration::from_secs(4)));
    }

    #[test]
    fn ring_keeps_three_targets_and_uses_only_valid_join_points() {
        let data = include_bytes!("../../tests/fixtures/blue.ts");
        // The join point is the IDR PES; the cached PAT and PMT go first.
        let (start, tracks, tables) = transport::inspect(data).unwrap();
        assert_eq!(start, 3 * SIZE);
        let joined = [&tables[..], &data[start..]].concat();
        assert_eq!(joined, data[SIZE..]);
        assert!(transport::inspect(&data[SIZE * 4..]).is_err());
        let (tx, rx) = watch::channel(Ring::default());
        let mut out = Output::new(tx);
        for i in 0..100 {
            out.reset = i == 1;
            out.publish(
                joined.clone(),
                tracks.clone(),
                if i == 1 { 9. } else { 1. },
                10,
            )
            .unwrap();
            assert_eq!(rx.borrow().target, Some(10));
        }
        {
            let ring = rx.borrow();
            // 30 one-second segments cover three target durations.
            assert_eq!(ring.segments.len(), 30);
            assert_eq!(ring.segments.front().unwrap().seq, 70);
            let total: f64 = ring.segments.iter().map(|s| s.duration).sum();
            assert!(total >= 30.);
            // The evicted cut still counts in EXT-X-DISCONTINUITY-SEQUENCE.
            assert_eq!(ring.skipped_discontinuities, 1);
        }
        // Large segments: the byte cap wins over the duration window.
        let big = joined.repeat(2 * 1024 * 1024 / joined.len());
        for _ in 0..40 {
            out.publish(big.clone(), tracks.clone(), 1., 10).unwrap();
        }
        {
            let ring = rx.borrow();
            assert!(ring.segments.iter().map(|s| s.data.len()).sum::<usize>() <= MAX_RING);
            assert!(ring.segments.len() < 30);
        }
        // Tiny segments: the count cap wins.
        for _ in 0..100 {
            out.publish(joined.clone(), tracks.clone(), 0.04, 10)
                .unwrap();
        }
        assert_eq!(rx.borrow().segments.len(), MAX_SEGMENTS);
    }
    #[test]
    fn alternates_stay_on_the_stream_origin() {
        let base = Url::parse("http://127.0.0.1:8987/key/stream/4").unwrap();
        let find = |link: &'static str| {
            let mut h = reqwest::header::HeaderMap::new();
            h.insert("link", link.parse().unwrap());
            alternate(&h, &base).map(String::from)
        };
        assert_eq!(
            find("<4/better>; rel=\"alternate\"").as_deref(),
            Some("http://127.0.0.1:8987/key/stream/4/better")
        );
        assert_eq!(
            find("<x>; rel=\"next\", <4/better>; rel=\"alternate\"").as_deref(),
            Some("http://127.0.0.1:8987/key/stream/4/better")
        );
        for bad in [
            "<4/better>; rel=\"next\"",
            "<http://127.0.0.1:8096/x>; rel=\"alternate\"",
            "<//example.com/x>; rel=\"alternate\"",
            "4/better; rel=\"alternate\"",
        ] {
            assert_eq!(find(bad), None, "{bad}");
        }
    }
    #[test]
    fn segment_length_falls_back_on_pts_jumps() {
        // Normal: keyframe PTS 0.6 s apart.
        assert_eq!(length(Some(0), Some(54_000), 0.05, 5), 0.6);
        // Forward jump past the target, backwards step, missing PTS: arrival time.
        assert_eq!(length(Some(0), Some(15 * 90_000), 0.3, 5), 0.3);
        assert_eq!(length(Some(90_000), Some(0), 0.3, 5), 0.3);
        assert_eq!(length(None, Some(0), 0.3, 5), 0.3);
        // Across the 33-bit wrap.
        assert_eq!(length(Some((1 << 33) - 45_000), Some(45_000), 0.05, 5), 1.0);
    }
    #[test]
    fn retained_segments_survive_eviction_within_byte_cap() {
        let data = include_bytes!("../../tests/fixtures/blue.ts");
        let (start, tracks, tables) = transport::inspect(data).unwrap();
        let joined = [&tables[..], &data[start..]].concat();
        let (tx, rx) = watch::channel(Ring::default());
        let mut out = Output::new(tx);
        for _ in 0..40 {
            out.publish(joined.clone(), tracks.clone(), 1., 10).unwrap();
        }
        {
            let ring = rx.borrow();
            assert_eq!(ring.segments.len(), 30);
            assert_eq!(ring.segments.front().unwrap().seq, 10);
            let retained: Vec<u64> = ring.retained.iter().map(|s| s.seq).collect();
            assert_eq!(retained, vec![6, 7, 8, 9]);
        }
        // Memory cap covers active plus retained segments together.
        let big = joined.repeat(2 * 1024 * 1024 / joined.len());
        for _ in 0..40 {
            out.publish(big.clone(), tracks.clone(), 1., 10).unwrap();
        }
        let ring = rx.borrow();
        let total_bytes: usize = ring
            .segments
            .iter()
            .chain(ring.retained.iter())
            .map(|s| s.data.len())
            .sum();
        assert!(total_bytes <= MAX_RING);
    }
    #[test]
    fn leading_audio_preserved_only_for_clean_hls_segments() {
        let data = include_bytes!("../../tests/fixtures/blue.ts");
        let pat = &data[SIZE..2 * SIZE];
        // Build a valid PMT with H.264 video (PID 256) and AAC audio (PID 257).
        let mut sec = vec![
            0x02, 0xb0, 0x17, 0x00, 0x01, 0xc1, 0x00, 0x00, 0xe1, 0x00, 0xf0, 0x00, 0x1b, 0xe1,
            0x00, 0xf0, 0x00, 0x0f, 0xe1, 0x01, 0xf0, 0x00,
        ];
        let crc = crc::Crc::<u32>::new(&crc::CRC_32_MPEG_2).checksum(&sec);
        sec.extend_from_slice(&crc.to_be_bytes());
        let mut pmt = [0xffu8; SIZE];
        pmt[..5].copy_from_slice(&[0x47, 0x50, 0x00, 0x10, 0x00]);
        pmt[5..5 + sec.len()].copy_from_slice(&sec);

        let pkt = |pid: u16, pusi: bool, tag: u8| {
            let mut p = [0u8; SIZE];
            p[0] = 0x47;
            p[1] = (if pusi { 0x40 } else { 0 }) | ((pid >> 8) as u8 & 0x1f);
            p[2] = pid as u8;
            p[3] = 0x10;
            p[4] = tag;
            p
        };
        let audio_orphan = pkt(257, false, 0xa0);
        let audio_start = pkt(257, true, 0xa1);
        let audio_cont = pkt(257, false, 0xa2);
        let non_idr = pkt(256, true, 0xb0);

        let clean = [
            pat,
            &pmt[..],
            &audio_orphan,
            &audio_start,
            &audio_cont,
            &data[3 * SIZE..],
        ]
        .concat();
        let (start, tracks, _) = transport::inspect(&clean).unwrap();
        assert_eq!(start, 5 * SIZE);
        let kept = transport::leading_audio(&clean[..start], &tracks);
        assert_eq!(kept, [&audio_start[..], &audio_cont[..]].concat());

        // When non-keyframe video precedes the IDR, pre-IDR audio belongs to dropped frames.
        let mid_gop = [
            pat,
            &pmt[..],
            &audio_start,
            &non_idr,
            &audio_cont,
            &data[3 * SIZE..],
        ]
        .concat();
        let (start, tracks, _) = transport::inspect(&mid_gop).unwrap();
        assert!(transport::leading_audio(&mid_gop[..start], &tracks).is_empty());
    }
    #[test]
    fn split_tail_keeps_audio_pes_continuations_with_closing_segment() {
        let pkt = |pid: u16, pusi: bool, tag: u8| {
            let mut p = [0u8; SIZE];
            p[0] = 0x47;
            p[1] = (if pusi { 0x40 } else { 0 }) | ((pid >> 8) as u8 & 0x1f);
            p[2] = pid as u8;
            p[3] = 0x10;
            p[4] = tag;
            p
        };
        let v_start = pkt(256, true, 1);
        let a_prev_cont = pkt(257, false, 2);
        let a_new_start = pkt(257, true, 3);
        let a_new_cont = pkt(257, false, 4);
        let v_cont = pkt(256, false, 5);
        let mut tail = [
            &v_start[..],
            &a_prev_cont,
            &a_new_start,
            &a_new_cont,
            &v_cont,
        ]
        .concat();
        let tables = pkt(0, true, 0);
        let mut next = tables.to_vec();
        let kept = transport::split_tail(&mut tail, 256, &mut next);
        assert_eq!(tail[..kept], a_prev_cont);
        assert_eq!(
            next,
            [&tables[..], &v_start, &a_new_start, &a_new_cont, &v_cont].concat()
        );
    }
}
