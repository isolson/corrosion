// Map a short playlist HEAD round trip to performance.now(), never the device clock.
export function liveClock(freshTune = false) {
  let startupUntil;
  let offset, sampled = -Infinity, canSeek = true;
  let rate = 1, progressAt = 0, progressGap = 0, suspended = false;
  return {
    sample(date, sent, received) {
      if (!Number.isFinite(date) || date <= 0 || received - sent > 250) return;
      sampled = (sent + received) / 2;
      offset = date - sampled;
    },
    adjust(video, date, now) {
      if (!video.paused && video.readyState >= 3 && startupUntil === undefined) startupUntil = now + 10000;
      if (video.paused) {
        if (startupUntil !== undefined) freshTune = false;
        startupUntil = undefined;
        canSeek = true;
        suspended = false;
      }
      let next = 1;
      if (Number.isFinite(date) && now - sampled < 16000 && !video.paused && !video.seeking && video.readyState >= 3) {
        const error = now + offset - date;
        const target = video.currentTime + error / 1000;
        const r = video.seekable, i = r.length - 1;
        if (i >= 0 && target >= r.start(i) && target < r.end(i)) {
          const gap = Math.abs(error);
          if (gap <= 15) suspended = false;
          const threshold = freshTune && now < startupUntil ? 120 : 750;
          freshTune = false;
          const align = canSeek && now < startupUntil && gap > threshold;
          canSeek = false;
          if (align) {
            video.currentTime = target;
          } else if (!suspended && gap > 15) {
            // Once aligned, ignore clock noise. Stop chasing a target that never converges.
            const direction = error > 0 ? 1.005 : 0.995;
            if ((rate === 1 && gap > 50) || rate === direction) {
              // Renew the timeout only on a net improvement larger than ordinary jitter.
              if (rate === 1 || progressGap - gap >= 50) {
                progressAt = now;
                progressGap = gap;
              }
              if (now - progressAt >= 160000) suspended = true;
              else next = direction;
            }
          }
        }
      }
      if (rate !== next) video.playbackRate = next;
      rate = next;
    },
  };
}

export function followLive(video, hls, path) {
  const clock = liveClock(true);
  let next = 0, pending;
  const timer = setInterval(() => {
    const now = performance.now();
    const date = hls ? hls.playingDate?.getTime() : video.getStartDate?.()?.getTime() + video.currentTime * 1000;
    clock.adjust(video, date, now);
    if (!Number.isFinite(date) || video.paused || video.readyState < 3 || now < next || pending) return;
    next = now + 8000;
    pending = new AbortController();
    const timeout = setTimeout(() => pending.abort(), 2000);
    fetch(path, { method: "HEAD", cache: "no-store", signal: pending.signal })
      .then((res) => {
        const value = res.ok && Number(res.headers.get("X-Corrosion-Playout-Ms"));
        if (value) clock.sample(value, now, performance.now());
        else next = now + 2000;
      })
      .catch(() => {}) // Timing is optional. Media errors belong to the player.
      .finally(() => {
        clearTimeout(timeout);
        pending = null;
      });
  }, 500);
  return () => {
    clearInterval(timer);
    pending?.abort();
    video.playbackRate = 1;
  };
}
