// Map a short playlist HEAD round trip to performance.now(), never the device clock.
export function liveClock() {
  let offset, sampled = -Infinity, sought = -Infinity;
  return {
    sample(date, sent, received) {
      if (!Number.isFinite(date) || date <= 0 || received - sent > 250) return;
      sampled = (sent + received) / 2;
      offset = date - sampled;
    },
    adjust(video, date, now) {
      let rate = 1;
      if (Number.isFinite(date) && now - sampled < 16000 && !video.paused && !video.seeking && video.readyState >= 3) {
        const error = now + offset - date;
        const target = video.currentTime + error / 1000;
        const r = video.seekable, i = r.length - 1;
        if (i >= 0 && target >= r.start(i) && target < r.end(i)) {
          if (Math.abs(error) > 750) {
            if (now - sought > 15000) {
              sought = now;
              video.currentTime = target;
            }
          } else if (Math.abs(error) > 15) rate = error > 0 ? 1.02 : 0.98;
        }
      }
      if (video.playbackRate !== rate) video.playbackRate = rate;
    },
  };
}

export function followLive(video, hls, path) {
  const clock = liveClock();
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
        if (res.ok) clock.sample(Number(res.headers.get("X-Corrosion-Playout-Ms")), now, performance.now());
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
