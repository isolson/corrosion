import { $, api, message } from "./api.js";
import { airingByChannel } from "./compose.js";
import { channelLogo, channelText, elapsed, h, icon, timeLeft } from "./ui.js";

const player = $("player"),
  video = player.querySelector("video");
const q = (s) => player.querySelector(s);
const unsupported =
  "This browser cannot direct-play this format. It may need HEVC or DTS support. Try the Apple TV app.";
const unreachable = "The stream stopped loading. Check the connection and try again.";
let hls,
  current,
  lease,
  timer,
  token = 0,
  opener,
  live = false,
  hideTimer,
  reporting = false,
  entry = false,
  tuned = null,
  lastId = null,
  lineup = [],
  programOf = () => undefined,
  nextOf = () => undefined,
  lineupLoading = null,
  zapTimer,
  swipe = null,
  started = false,
  reopened = 0,
  sources = [],
  sourceIndex = 0,
  qualityMode = "auto",
  failedSources = new Set(),
  stallTimer = null,
  stallTimes = [],
  decodeTimer = null,
  upgradeTimer = null,
  lastSwitchAt = 0,
  upgrades = 0,
  seeking = false;

// The player owns one history entry (#/play/{id}) while it is open, so the hardware Back button and
// the browser Back button close the player and leave the screen underneath alone.
function pushEntry(id) {
  const state = { play: id },
    url = "#/play/" + id;
  if (entry) history.replaceState(state, "", url);
  else (history.pushState(state, "", url), (entry = true));
}

// ---- negotiation ----
const can = (t) => !!video.canPlayType(t);
const supported = (map) =>
  Object.entries(map)
    .filter(([, t]) => can(t))
    .map(([k]) => k);
function deviceProfile() {
  const v = supported({
    h264: 'video/mp4; codecs="avc1.42E01E"',
    vp8: 'video/webm; codecs="vp8"',
    vp9: 'video/webm; codecs="vp9"',
    av1: 'video/mp4; codecs="av01.0.05M.08"',
    hevc: 'video/mp4; codecs="hvc1"',
    // Dolby Vision profile 5. The server requires it for files without a fallback base layer.
    dvh1: 'video/mp4; codecs="dvh1.05.06"',
    dvhe: 'video/mp4; codecs="dvhe.05.06"',
  });
  const a = supported({
    aac: 'audio/mp4; codecs="mp4a.40.2"',
    mp3: "audio/mpeg",
    opus: 'audio/webm; codecs="opus"',
    vorbis: 'audio/webm; codecs="vorbis"',
    flac: "audio/flac",
    ac3: 'audio/mp4; codecs="ac-3"',
    eac3: 'audio/mp4; codecs="ec-3"',
  });
  // The trailing comma adds an empty codec so a video without an audio track still matches.
  return {
    DirectPlayProfiles: [
      {
        Type: "Video",
        Container: "mp4,m4v,webm,mkv",
        VideoCodec: v.join(","),
        AudioCodec: a.join(",") + ",",
      },
    ],
  };
}

// ---- progress reporting ----
function report(event, ticks = Math.floor(video.currentTime * 1e7)) {
  if (current)
    return api("/Sessions/Playing" + event, "POST", {
      ItemId: current,
      MediaSourceId: sources[sourceIndex]?.Id,
      PositionTicks: ticks,
    });
}
function startReporting() {
  clearInterval(timer);
  reporting = true;
  timer = setInterval(
    () =>
      report("/Progress").catch(() =>
        message("Progress could not be saved.", true),
      ),
    15000,
  );
}
window.addEventListener("pagehide", () => {
  if (lease) navigator.sendBeacon("/LiveStreams/Close?LiveStreamId=" + lease);
  if (current)
    navigator.sendBeacon(
      "/Sessions/Playing/Stopped",
      JSON.stringify({
        ItemId: current,
        PositionTicks: Math.floor(video.currentTime * 1e7),
      }),
    );
});

// ---- overlay ----
function wake() {
  player.dataset.chrome = "";
  clearTimeout(hideTimer);
  hideTimer = setTimeout(() => {
    const holding =
      "error" in player.dataset ||
      "guide" in player.dataset ||
      !q(".cc .menu").hidden ||
      !q(".qual-menu").hidden ||
      (video.paused && !video.ended);
    if (!holding) delete player.dataset.chrome;
  }, 3000);
}
function reveal(item, isLive, context) {
  // A channel change in place keeps the opener of the first tune.
  if (!("open" in player.dataset)) opener = document.activeElement;
  live = isLive;
  q(".now-title").textContent = item.Name;
  q(".now-sub").textContent = context;
  q(".live-pill").hidden = !isLive;
  const logo = q(".now-logo");
  logo.hidden = !isLive;
  logo.classList.toggle("channel", isLive);
  logo.replaceChildren(
    ...(isLive ? [channelLogo(item, "hud-logo", { ui: "hud-logo" })] : []),
  );
  player.toggleAttribute("data-live", isLive);
  q("[data-act=ch-last]").hidden = !lastId;
  paintDeck(item, isLive, context);
  q(".player-error").hidden = true;
  delete player.dataset.error;
  player.dataset.loading = "";
  document.body.dataset.player = "1";
  $("app").inert = true;
  player.dataset.open = "";
  player.focus({ preventScroll: true });
  wake();
}
function conceal() {
  delete document.body.dataset.player;
  $("app").inert = false;
  delete player.dataset.open;
  delete player.dataset.chrome;
  clearTimeout(hideTimer);
  // A hidden player left in full screen shows a blank screen: leave full screen with it.
  if (player.contains(document.fullscreenElement)) document.exitFullscreen().catch(() => {});
  else if (video.webkitDisplayingFullscreen) video.webkitExitFullscreen?.();
  if (opener?.isConnected) opener.focus({ preventScroll: true });
}
function fail(text) {
  if (current) {
    token++;
    teardown({ keep: true, keepOverlay: true })?.catch(() => {});
  }
  delete player.dataset.loading;
  const box = q(".player-error");
  const close = h("button", { class: "btn glass fx", onclick: () => stop() }, icon("x"), "Close");
  box.replaceChildren(
    h("h2", { id: "playerErrorTitle", text: "Can't play this title" }),
    h("p", { text }),
    close,
  );
  box.setAttribute("aria-labelledby", "playerErrorTitle");
  box.hidden = false;
  player.dataset.error = "";
  player.dataset.chrome = "";
  // The card is a dialog: focus its only action so Enter and Escape land on it (Tab is trapped below).
  close.focus({ preventScroll: true });
}
q(".player-error").addEventListener("keydown", (e) => {
  if (e.key !== "Tab") return;
  const buttons = [...e.currentTarget.querySelectorAll("button")];
  if (!buttons.length) return;
  e.preventDefault();
  const i = buttons.indexOf(document.activeElement);
  buttons[(i + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length].focus();
});

// `pop`: the history entry is already gone (the user went Back). `keep`: a new play() reuses the entry.
export async function stop(opts = {}) {
  token++;
  await teardown(opts)?.catch(() => {});
}
// Synchronous teardown: the old stream is gone before this returns. Only the lease release is a
// network call, handed back so the caller decides whether to wait for it.
function teardown({ pop = false, keep = false, zap = false, keepOverlay = false } = {}) {
  if (!zap) {
    closeGuide(false);
    cancelSurf();
    clearTimeout(zapTimer);
    q("[data-ui=zap-banner]").hidden = true;
  }
  if (!keep) tuned = lastId = null;
  clearInterval(timer);
  clearTimeout(stallTimer);
  clearTimeout(decodeTimer);
  clearInterval(upgradeTimer);
  stallTimer = decodeTimer = upgradeTimer = null;
  stallTimes = [];
  sources = [];
  sourceIndex = 0;
  qualityMode = "auto";
  failedSources = new Set();
  lastSwitchAt = 0;
  upgrades = 0;
  started = false;
  seeking = false;
  q(".qual").hidden = true;
  q("[data-deck=qual]").hidden = true;
  q(".qual-menu").hidden = true;
  q(".cc .menu").hidden = true;
  // Stop fetching before the lease closes, or a segment still in flight answers 404.
  const position = Math.floor(video.currentTime * 1e7);
  hls?.destroy();
  hls = null;
  video.onerror = null;
  video.pause();
  video.removeAttribute("src");
  video.replaceChildren();
  video.load();
  const end = lease
    ? api("/LiveStreams/Close?LiveStreamId=" + lease, "POST")
    : reporting
      ? report("/Stopped", position)
      : null;
  current = lease = null;
  reporting = false;
  if (!zap && !keepOverlay) conceal();
  if (entry && !keep) {
    entry = false;
    if (!pop && history.state?.play) history.back();
  }
  return end;
}

function context(item) {
  if (item.Type === "TvChannel")
    return ["Ch " + item.Number, item.__program].filter(Boolean).join(" · ");
  if (item.Type === "Episode")
    return [
      item.SeriesName,
      "S" + (item.ParentIndexNumber || 1) + " E" + (item.IndexNumber || 1),
    ].join(" · ");
  return [item.ProductionYear, item.OfficialRating].filter(Boolean).join(" · ");
}

// ---- multi-source quality, fallback and adaptive switching ----
function shortName(s, idx) {
  if (!s) return "Auto";
  if (idx === 0) {
    const v = s.MediaStreams?.find((m) => m.Type === "Video");
    const h = v?.Height || 0;
    const res = h >= 1600 ? "4K" : h >= 900 ? "1080p" : h >= 600 ? "720p" : h > 0 ? "480p" : "";
    return res ? "Original (" + res + ")" : "Original";
  }
  return s.Name || "Fallback";
}
function sourceLabel(s, idx) {
  const base = shortName(s, idx);
  const mbps = s?.Bitrate ? (s.Bitrate / 1e6).toFixed(1) + " Mbps" : "";
  return mbps ? base + " · " + mbps : base;
}
function attachTracks(s, activeSubIdx = -1) {
  video.replaceChildren();
  const tracks = (s?.MediaStreams || []).filter((m) => m.Type === "Subtitle" && m.DeliveryUrl);
  tracks.forEach((m, i) => {
    const t = h("track", {
      label: m.DisplayTitle || m.Language || "Subtitles",
      kind: "subtitles",
      src: m.DeliveryUrl,
    });
    if (i === activeSubIdx) t.default = true;
    video.append(t);
  });
}
function qualityMenu() {
  const show = !live && sources.length > 1;
  q(".qual").hidden = !show;
  q("[data-deck=qual]").hidden = !show;
  const box = q(".qual-menu");
  if (!show) {
    box.hidden = true;
    box.replaceChildren();
    return;
  }
  const active = sources[sourceIndex];
  const autoText = "Auto (" + shortName(active, sourceIndex) + ")";
  const pick = (mode, idx) => {
    box.hidden = true;
    if (mode === "auto") {
      qualityMode = "auto";
      qualityMenu();
      return;
    }
    qualityMode = "manual";
    if (idx !== sourceIndex) switchSource(idx, { manual: true });
    else qualityMenu();
  };
  box.replaceChildren(
    h(
      "button",
      {
        type: "button",
        role: "menuitemradio",
        "aria-checked": qualityMode === "auto",
        data: { ui: "quality-option", quality: "auto" },
        onclick: () => pick("auto", sourceIndex),
      },
      icon(qualityMode === "auto" ? "check" : "layers"),
      autoText,
    ),
    ...sources.map((s, i) =>
      h(
        "button",
        {
          type: "button",
          role: "menuitemradio",
          "aria-checked": qualityMode === "manual" && i === sourceIndex,
          data: { ui: "quality-option", quality: s.Id },
          onclick: () => pick("manual", i),
        },
        icon(qualityMode === "manual" && i === sourceIndex ? "check" : "layers"),
        sourceLabel(s, i),
      ),
    ),
  );
}
function cycleQuality() {
  if (live || sources.length < 2) return;
  qualityMode = "manual";
  const next = (sourceIndex + 1) % sources.length;
  switchSource(next, { manual: true, notice: "Quality: " + shortName(sources[next], next) });
}
function clearAdaptiveTimers() {
  clearTimeout(stallTimer);
  clearTimeout(decodeTimer);
  stallTimer = decodeTimer = null;
}
function switchSource(idx, { manual = false, notice = null } = {}) {
  const next = sources[idx];
  if (!next || live) return;
  clearAdaptiveTimers();
  const resumeAt = Number.isFinite(video.currentTime) ? video.currentTime : 0;
  const wasPaused = video.paused && started;
  const subIdx = [...video.textTracks].findIndex((t) => t.mode === "showing");
  sourceIndex = idx;
  lastSwitchAt = Date.now();
  stallTimes = [];
  started = wasPaused;
  player.dataset.loading = "";
  attachTracks(next, subIdx);
  video.src = next.DirectStreamUrl;
  if (resumeAt > 0) video.currentTime = resumeAt;
  menu();
  qualityMenu();
  if (notice) message(notice);
  if (!wasPaused) {
    const mine = token;
    video.play().catch((e) => {
      if (mine === token && sources[sourceIndex] === next && e.name === "NotSupportedError" && !tryFallback("decode"))
        fail(unsupported);
    });
  }
  if (manual) report("/Progress").catch(() => {});
}
function tryFallback(reason) {
  if (live || sources.length < 2) return false;
  const cur = sources[sourceIndex];
  if (reason !== "stall" && cur?.Id) failedSources.add(cur.Id);
  const nextIdx = sources.findIndex((s, i) => i > sourceIndex && !failedSources.has(s.Id));
  if (nextIdx < 0) return false;
  const label = shortName(sources[nextIdx], nextIdx);
  const notice =
    reason === "stall"
      ? "Switched to " + label + " due to slow connection."
      : "Switched to " + label + " for compatibility.";
  switchSource(nextIdx, { notice });
  return true;
}
function armDecodeCheck() {
  clearTimeout(decodeTimer);
  if (live || !current) return;
  const checkToken = token;
  const checkIdx = sourceIndex;
  const startAt = video.currentTime;
  decodeTimer = setTimeout(() => {
    if (checkToken !== token || checkIdx !== sourceIndex || live || video.paused || video.ended) return;
    const s = sources[sourceIndex];
    if (!s) return;
    const advanced = video.currentTime - startAt;
    if (advanced < 0.4) return;
    const hasVideo = s.MediaStreams?.some((m) => m.Type === "Video");
    const frames = video.getVideoPlaybackQuality?.()?.totalVideoFrames;
    if (hasVideo && (video.videoWidth === 0 || (typeof frames === "number" && frames === 0 && advanced >= 1.2))) {
      if (!tryFallback("video")) fail("This browser couldn't decode the video track.");
      return;
    }
    const hasAudio = s.MediaStreams?.some((m) => m.Type === "Audio");
    if (
      hasAudio &&
      !video.muted &&
      video.volume > 0 &&
      typeof video.webkitAudioDecodedByteCount === "number" &&
      video.webkitAudioDecodedByteCount === 0 &&
      advanced >= 1.5
    ) {
      if (!tryFallback("audio")) fail("This browser couldn't decode the audio track.");
    }
  }, 1800);
}
function maybeUpgrade() {
  if (live || qualityMode !== "auto" || sourceIndex <= 0 || upgrades >= 2 || video.paused || !started) return;
  const now = Date.now();
  if (now - lastSwitchAt < 60000) return;
  if (stallTimes.some((t) => now - t < 60000)) return;
  const higher = sources[sourceIndex - 1];
  if (!higher || failedSources.has(higher.Id)) return;
  const b = video.buffered;
  const ahead = b.length ? b.end(b.length - 1) - video.currentTime : 0;
  if (ahead < 25) return;
  const downlink = navigator.connection?.downlink;
  if (typeof downlink === "number" && downlink > 0 && higher.Bitrate && downlink * 1e6 < higher.Bitrate * 1.5) return;
  upgrades++;
  switchSource(sourceIndex - 1, { notice: "Upgraded to " + shortName(higher, sourceIndex - 1) + "." });
}

// ---- live streams ----
// One tuner lease for channel `item`: its LiveStreamId and the HLS path that serves it.
export async function openLease(item) {
  const info = await api("/Items/" + item.Id + "/PlaybackInfo", "POST", { DeviceProfile: deviceProfile() });
  const source = info.MediaSources?.[0];
  if (!source?.LiveStreamId || !source.Path) {
    if (source?.LiveStreamId) await closeLease(source.LiveStreamId);
    throw Object.assign(Error(unsupported), { status: 415 });
  }
  return { lease: source.LiveStreamId, path: source.Path };
}
export const closeLease = (id) => api("/LiveStreams/Close?LiveStreamId=" + id, "POST").catch(() => {});
// Plays live HLS `path` in `el`. hls.js first (error recovery, buffering control): Chromium reports partial
// native HLS support. Safari/iOS/tvOS without MSE fall back to native HLS. Returns the hls.js instance, null
// for native HLS, or false when the browser plays neither. `failed` runs on a fatal stream error.
export function attachLive(el, path, failed) {
  if (window.Hls?.isSupported()) {
    // Live channels need no in-band text: hls.js would add a `data:,WEBVTT` placeholder <track>
    // for ID3 metadata, WebVTT renditions or CEA-608/708 captions, and the `media-src 'self' blob:`
    // CSP blocks it with one console error per tune. Playback is unaffected.
    const x = new Hls({
      liveSyncDurationCount: 2,
      enableID3MetadataCues: false,
      enableWebVTT: false,
      enableCEA708Captions: false,
      renderTextTracksNatively: false,
    });
    x.on(Hls.Events.ERROR, (_, data) => data.fatal && failed());
    x.loadSource(path);
    x.attachMedia(el);
    return x;
  }
  if (!el.canPlayType("application/vnd.apple.mpegurl")) return false;
  el.src = path;
  el.onerror = failed;
  return null;
}

// `handoff`: a lease the Live guide preview already opened on this channel ({ lease, path }). The player
// takes it over instead of tuning a second time.
export async function play(item, handoff = null) {
  const isLive = item.Type === "TvChannel";
  const zapping = isLive && live && "open" in player.dataset;
  // Claim the generation and the tuned channel before any await, so rapid zaps each build on the last.
  const mine = ++token;
  reopened = 0;
  if (!zapping) lastId = null;
  tuned = isLive ? item : null;
  const released = teardown({ keep: true, zap: zapping });
  if (isLive) ensureLineup().catch(() => {});
  pushEntry(item.Id);
  reveal(item, isLive, context(item));
  // The tuner may be limited: wait for the old lease to go back, unless a newer tune took over.
  await released?.catch(() => {});
  if (mine !== token) {
    if (handoff) closeLease(handoff.lease);
    return;
  }
  try {
    const info =
      isLive && handoff
        ? { MediaSources: [{ LiveStreamId: handoff.lease, Path: handoff.path }] }
        : await api("/Items/" + item.Id + "/PlaybackInfo", "POST", {
            DeviceProfile: deviceProfile(),
          });
    const list = info.MediaSources || [];
    const source = list[0];
    if (mine !== token) {
      // Zapped away before this answer came: hand the unused tuner lease back.
      if (source?.LiveStreamId)
        api("/LiveStreams/Close?LiveStreamId=" + source.LiveStreamId, "POST").catch(() => {});
      return;
    }
    if (info.ErrorCode === "NoCompatibleStream" || !source)
      return fail(unsupported);
    video.onerror = () => {
      if (mine !== token) return;
      if (!isLive) return mediaFailed(mine, sources[sourceIndex].DirectStreamUrl);
      fail(unsupported);
    };
    video.replaceChildren();
    if (isLive) {
      lease = source.LiveStreamId;
      const channelFailed = () => {
        message("Channel unavailable right now.", true);
        stop();
      };
      const x = attachLive(video, source.Path, () => mine === token && channelFailed());
      if (x === false) return fail(unsupported);
      hls = x;
    } else {
      current = item.Id;
      sources = list;
      sourceIndex = 0;
      qualityMode = "auto";
      lastSwitchAt = Date.now();
      // Start on a lower tier immediately when the browser reports a slow link well below source[0].
      const downlink = navigator.connection?.downlink;
      if (sources.length > 1 && typeof downlink === "number" && downlink > 0) {
        const cap = downlink * 1e6 * 0.85;
        const fit = sources.findIndex((s) => !s.Bitrate || s.Bitrate <= cap);
        if (fit > 0) sourceIndex = fit;
      }
      const chosen = sources[sourceIndex];
      attachTracks(chosen);
      video.src = chosen.DirectStreamUrl;
      const startAt = (item.UserData?.PlaybackPositionTicks || 0) / 1e7;
      video.currentTime = startAt;
      await report("");
      if (mine !== token) return;
      startReporting();
      if (sources.length > 1) upgradeTimer = setInterval(maybeUpgrade, 15000);
    }
    menu();
    qualityMenu();
    const initial = sources[sourceIndex];
    try {
      await video.play();
    } catch (e) {
      // Safari rejects with AbortError when a seek or pause interrupts the start. The error event
      // reports real failures.
      if (mine === token && sources[sourceIndex] === initial && e.name === "NotSupportedError" && !tryFallback("decode"))
        fail(unsupported);
    }
  } catch (err) {
    if (mine !== token) return;
    await stop();
    message(
      isLive && (err.status === 502 || err.status === 504)
        ? "Channel unavailable right now."
        : err.message,
      true,
    );
  }
}

// A media error after the first frame is usually a dropped connection: Safari keeps playing from its
// buffer. Reopen the stream at the same spot, at most once every 10 s, before giving up.
function mediaFailed(mine, url) {
  if (mine !== token) return;
  const code = video.error?.code;
  if ((!started || code === MediaError.MEDIA_ERR_DECODE || code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED)
      && tryFallback("decode")) return;
  if (!started || Date.now() - reopened < 10000)
    return fail(code === MediaError.MEDIA_ERR_NETWORK ? unreachable : unsupported);
  reopened = Date.now();
  const at = video.currentTime,
    paused = video.paused;
  video.src = url;
  video.currentTime = at;
  if (!paused) video.play().catch(() => {});
}

// Series: resume an episode in progress, else the next unwatched one, else the first.
export async function playSeries(series) {
  const [resume, next] = await Promise.all([
    api("/UserItems/Resume?EnableChapters=false"),
    api("/Shows/NextUp?EnableChapters=false"),
  ]);
  const mine = (e) => e.SeriesId === series.Id;
  const episode =
    resume.Items.find(mine) ||
    next.Items.find(mine) ||
    (await api("/Shows/" + series.Id + "/Episodes?EnableChapters=false")).Items[0];
  if (!episode) throw Error("No episodes available.");
  return play(episode);
}

// ---- chrome ----
const clock = (s) => {
  s = Math.max(0, Math.floor(s));
  const m = Math.floor(s / 60) % 60,
    sec = String(s % 60).padStart(2, "0");
  return s >= 3600
    ? Math.floor(s / 3600) + ":" + String(m).padStart(2, "0") + ":" + sec
    : m + ":" + sec;
};
function paint() {
  const d = video.duration,
    ok = Number.isFinite(d) && d > 0;
  const b = video.buffered;
  for (const scrub of player.querySelectorAll(".scrub")) {
    scrub.style.setProperty("--p", ok ? video.currentTime / d : 0);
    scrub.style.setProperty("--b", ok && b.length ? b.end(b.length - 1) / d : 0);
    scrub.setAttribute("aria-valuenow", Math.round(video.currentTime));
  }
  q(".remaining").textContent =
    live || !ok ? "" : "-" + clock(d - video.currentTime);
  const paused = video.paused;
  const playGlyph = paused ? "play" : "pause";
  for (const t of player.querySelectorAll("[data-act=toggle], [data-deck=toggle]")) {
    if (t.dataset.glyph !== playGlyph) {
      t.dataset.glyph = playGlyph;
      t.replaceChildren(icon(playGlyph));
      t.setAttribute("aria-label", paused ? "Play" : "Pause");
    }
  }
  q(".live-pill").toggleAttribute(
    "data-behind",
    live && (video.paused || (hls?.liveSyncPosition != null && hls.liveSyncPosition - video.currentTime > 8)),
  );
  const muted = video.muted || video.volume === 0;
  const muteGlyph = muted ? "muted" : "volume";
  for (const mute of player.querySelectorAll("[data-act=mute], [data-deck=mute]")) {
    if (mute.dataset.glyph !== muteGlyph) {
      mute.dataset.glyph = muteGlyph;
      mute.replaceChildren(icon(muteGlyph));
      mute.setAttribute("aria-label", muted ? "Unmute" : "Mute");
    }
  }
}
for (const e of [
  "timeupdate",
  "progress",
  "play",
  "pause",
  "volumechange",
  "durationchange",
  "loadedmetadata",
  "seeked",
])
  video.addEventListener(e, paint);
video.addEventListener("seeking", () => {
  seeking = true;
  clearTimeout(stallTimer);
  stallTimer = null;
});
video.addEventListener("seeked", () => (seeking = false));
for (const event of ["seeked", "canplay"]) {
  video.addEventListener(event, () => {
    if (current && video.paused && !video.seeking) delete player.dataset.loading;
  });
}
video.addEventListener("playing", () => {
  started = true;
  delete player.dataset.loading;
  clearTimeout(stallTimer);
  stallTimer = null;
  armDecodeCheck();
  wake();
});
video.addEventListener("waiting", () => {
  player.dataset.loading = "";
  if (live || seeking || video.paused || !started || qualityMode !== "auto" || sources.length < 2) return;
  const now = Date.now();
  stallTimes = stallTimes.filter((t) => now - t < 30000);
  stallTimes.push(now);
  if (stallTimes.length >= 2) {
    tryFallback("stall");
    return;
  }
  clearTimeout(stallTimer);
  stallTimer = setTimeout(() => {
    if (!video.paused && !seeking && qualityMode === "auto") tryFallback("stall");
  }, 4000);
});
// Safari can resume after a stall without firing "playing": moving time clears the spinner too.
let lastTime = 0;
video.addEventListener("timeupdate", () => {
  if (!video.paused && video.currentTime !== lastTime) {
    started = true;
    clearTimeout(stallTimer);
    stallTimer = null;
    delete player.dataset.loading;
  }
  lastTime = video.currentTime;
});
video.addEventListener("ended", () => {
  clearInterval(timer);
  clearAdaptiveTimers();
  report("/Stopped")?.catch(() => {});
  reporting = false;
});
video.addEventListener("play", () => {
  if (current && !reporting)
    report("")
      .then(startReporting)
      .catch(() => {});
});

const seek = (s) => {
  if (!live)
    video.currentTime = Math.min(
      Math.max(0, video.currentTime + s),
      video.duration || Infinity,
    );
};
const toggle = () => (video.paused ? video.play() : video.pause());
function toggleMute() {
  if (video.muted || video.volume === 0) {
    video.muted = false;
    if (video.volume === 0) video.volume = 1;
  } else video.muted = true;
  paint();
}
function fullscreen() {
  if (document.fullscreenElement) document.exitFullscreen();
  else if (player.requestFullscreen) player.requestFullscreen();
  else video.webkitEnterFullscreen?.();
}
function menu() {
  const tracks = [...video.textTracks];
  const box = q(".cc .menu");
  q(".cc").hidden = !tracks.length;
  q("[data-deck=cc]").hidden = !tracks.length;
  const pick = (t) => {
    tracks.forEach((x) => (x.mode = x === t ? "showing" : "disabled"));
    box.hidden = true;
    menu();
  };
  box.replaceChildren(
    h(
      "button",
      {
        role: "menuitemradio",
        "aria-checked": !tracks.some((t) => t.mode === "showing"),
        onclick: () => pick(null),
      },
      icon("captionsoff"),
      "Off",
    ),
    ...tracks.map((t) =>
      h(
        "button",
        {
          role: "menuitemradio",
          "aria-checked": t.mode === "showing",
          onclick: () => pick(t),
        },
        icon("captions"),
        t.label || "Subtitles",
      ),
    ),
  );
}
// Back to the live edge: hls.js knows it; native HLS exposes the end of the seekable range.
function goLive() {
  const r = video.seekable;
  const t = hls?.liveSyncPosition ?? (r.length ? r.end(r.length - 1) : NaN);
  if (Number.isFinite(t)) video.currentTime = t;
  video.play()?.catch(() => {});
}

// ---- channel zapping ----
function ensureLineup() {
  if (lineup.length) return Promise.resolve();
  lineupLoading ??= Promise.all([
    api("/LiveTv/Channels"),
    api("/LiveTv/Programs?IsAiring=true").catch(() => ({ Items: [] })),
  ])
    .then(([c, p]) => {
      if (lineup.length) return;
      lineup = c.Items;
      const airing = airingByChannel(p.Items);
      programOf = (id) => airing.get(id);
      // Tuned straight from Search: the open deck or drawer was drawn before the lineup arrived.
      if (live && "open" in player.dataset) {
        if (deckOn()) renderDeck();
        if (guideOpen()) renderDrawer();
      }
    })
    .finally(() => (lineupLoading = null));
  return lineupLoading;
}
// The Live TV screen hands over its channels and airing programmes so zapping needs no extra request.
export function setLineup(list, programFor, nextFor = () => undefined) {
  lineup = list;
  programOf = programFor;
  nextOf = nextFor;
  if (guideOpen()) renderDrawer();
  if (deckOn()) renderDeck();
}
function banner(c) {
  const box = q("[data-ui=zap-banner]");
  box.replaceChildren(
    channelLogo(c, "zap-logo", { ui: "zap-logo" }),
    h(
      "div",
      {},
      h("strong", { text: "Ch " + c.Number + " · " + c.Name }),
      h("span", { text: programOf(c.Id)?.Name || "" }),
    ),
  );
  box.hidden = false;
  clearTimeout(zapTimer);
  zapTimer = setTimeout(() => (box.hidden = true), 2400);
}
function tune(c) {
  if (!c || c.Id === tuned?.Id) return;
  lastId = tuned?.Id ?? null;
  q("[data-act=ch-last]").hidden = !lastId;
  banner(c);
  return play({ ...c, __program: programOf(c.Id)?.Name });
}
// +1 is the next channel in the list (wraps); -1 the previous.
async function zap(step) {
  if (!live) return;
  cancelSurf();
  await ensureLineup().catch(() => {});
  if (lineup.length < 2) return;
  const i = lineup.findIndex((c) => c.Id === tuned?.Id);
  const at = i < 0 ? (step > 0 ? -1 : 0) : i;
  tune(lineup[(at + step + lineup.length) % lineup.length]);
}
const recall = () => live && tune(lineup.find((c) => c.Id === lastId));

// ---- surf picker ----
// Up and Down from a keyboard or a TV remote work as on Apple TV: the first press reveals the picker on the
// playing channel, later presses step it, and it tunes 1.2 s after the last one or at once on Enter.
// Escape, or 3 s without a step, closes it untouched. Touch swipes and the HUD buttons still zap at once.
const SURF_SETTLE = 1200,
  SURF_REVEAL = 3000;
const surfBox = q("[data-ui=surf-picker]");
let surfAt = null,
  surfTimer;
const surfing = () => surfAt != null;
async function surf(step) {
  if (!live || guideOpen()) return;
  await ensureLineup().catch(() => {});
  if (!lineup.length || !live) return;
  const n = lineup.length;
  let dir = 0;
  if (!surfing()) surfAt = tuned?.Id ?? lineup[0].Id;
  else {
    const i = lineup.findIndex((c) => c.Id === surfAt);
    surfAt = lineup[(Math.max(i, 0) + step + n) % n].Id;
    dir = step;
  }
  paintSurf(dir);
  clearTimeout(surfTimer);
  surfTimer = setTimeout(dir ? commitSurf : cancelSurf, dir ? SURF_SETTLE : SURF_REVEAL);
}
function commitSurf() {
  const c = lineup.find((x) => x.Id === surfAt);
  cancelSurf();
  tune(c);
}
function cancelSurf() {
  clearTimeout(surfTimer);
  surfAt = null;
  surfBox.hidden = true;
  surfBox.replaceChildren();
}
// The picked channel between its neighbours; the arrow on the side it moved toward lights up.
function paintSurf(dir) {
  const i = lineup.findIndex((c) => c.Id === surfAt);
  const at = (k) => lineup[(i + k + lineup.length) % lineup.length];
  const seen = new Set();
  const win = (i < 0 ? [tuned] : [at(-1), at(0), at(1)]).filter((c) => c && !seen.has(c.Id) && seen.add(c.Id));
  const row = (c) => {
    const p = programOf(c.Id),
      bar = h("i", {});
    bar.style.width = (p ? elapsed(p) : 0).toFixed(1) + "%";
    return h(
      "div",
      { class: "surf-row", "aria-current": c.Id === surfAt ? "true" : null, data: { ui: "surf-channel", id: c.Id } },
      channelLogo(c, "dr-logo", { ui: "surf-logo" }),
      h(
        "span",
        { class: "dr-who" },
        h("strong", {}, h("span", { class: "dr-num", text: c.Number }), c.Name),
        h("span", { class: "dr-prog", text: p ? p.Name : "No guide data" }),
        c.Id === surfAt ? h("span", { class: "dr-bar" }, bar) : null,
      ),
      c.Id === tuned?.Id ? h("span", { class: "dr-live", data: { ui: "live-badge" } }, icon("live"), "LIVE") : null,
    );
  };
  surfBox.replaceChildren(
    h("span", { class: "surf-arrow", "data-on": dir < 0 ? "" : null, "aria-hidden": "true" }, icon("up")),
    ...win.map(row),
    h("span", { class: "surf-arrow", "data-on": dir > 0 ? "" : null, "aria-hidden": "true" }, icon("down")),
  );
  surfBox.hidden = false;
}

// ---- guide drawer ----
const drawer = q("[data-ui=live-drawer]");
const drawerFilter = q("[data-ui=drawer-filter]");
const guideOpen = () => "guide" in player.dataset;
const clockOf = (iso) => new Date(iso).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
// One channel row for the drawer and the foldable deck: logo tile, number, name, airing show, time left.
function channelRow(c, ui, pick) {
  const p = programOf(c.Id),
    n = nextOf(c.Id),
    on = c.Id === tuned?.Id,
    bar = h("i", {});
  bar.style.width = (p ? elapsed(p) : 0).toFixed(1) + "%";
  return h(
    "button",
    {
      type: "button",
      class: "dr-row fx",
      "aria-current": on ? "true" : null,
      title: n ? "Next · " + clockOf(n.StartDate) + " · " + n.Name : null,
      data: { ui, id: c.Id },
      onclick: pick,
    },
    channelLogo(c, "dr-logo", { ui: ui === "drawer-channel" ? "drawer-logo" : "deck-logo" }),
    h(
      "span",
      { class: "dr-who" },
      h("strong", {}, h("span", { class: "dr-num", text: c.Number }), c.Name),
      h(
        "span",
        { class: "dr-sub" },
        h("span", { class: "dr-prog", text: p ? p.Name : "No guide data" }),
        h("span", { class: "dr-left", text: p ? timeLeft(p) : "" }),
      ),
      h("span", { class: "dr-bar" }, bar),
    ),
    // The tuned row has a badge instead of a chevron; an empty cell keeps its bar as wide as the others.
    on
      ? [h("span", { class: "dr-live", data: { ui: "live-badge" } }, icon("live"), "LIVE"), h("span", { class: "dr-pad", "aria-hidden": "true" })]
      : h("span", { class: "dr-go", "aria-hidden": "true" }, icon("chevron")),
  );
}
const matching = (term) => {
  const t = term.trim().toLowerCase();
  return lineup.filter((c) => !t || channelText(c, programOf(c.Id)).includes(t));
};
function fillList(list, term, ui, pick) {
  const keep = list.scrollTop;
  const rows = matching(term).map((c) => channelRow(c, ui, () => pick(c)));
  list.replaceChildren(
    ...(rows.length ? rows : lineup.length ? [h("p", { class: "dr-empty", data: { ui: "no-match" }, text: "No matching channels" })] : []),
  );
  list.scrollTop = keep;
}
function renderDrawer() {
  fillList(q("[data-ui=drawer-list]"), drawerFilter.value, "drawer-channel", (c) => {
    closeGuide();
    tune(c);
  });
}
drawerFilter.addEventListener("input", renderDrawer);
const activeRow = () => q("[data-ui=drawer-list] [aria-current]");
async function openGuide() {
  if (!live || guideOpen()) return;
  cancelSurf();
  // A folded screen has the channel list on its own half already: the Guide key goes to its filter.
  if (deckOn()) return q("[data-ui=deck-filter]").focus({ preventScroll: true });
  player.dataset.guide = "";
  drawer.inert = false;
  wake();
  renderDrawer();
  const first = lineup.length === 0;
  await ensureLineup().catch(() => message("Guide unavailable right now.", true));
  if (!guideOpen()) return;
  if (first) renderDrawer();
  const row = activeRow() || q("[data-ui=drawer-list] button");
  row?.scrollIntoView({ block: "center" });
  (row || q("[data-ui=drawer-close]")).focus({ preventScroll: true });
}
function closeGuide(refocus = true) {
  if (!guideOpen()) return;
  delete player.dataset.guide;
  drawer.inert = true;
  drawerFilter.value = "";
  if (refocus) player.focus({ preventScroll: true });
}
q("[data-ui=drawer-scrim]").addEventListener("click", () => closeGuide());

// ---- foldables: Surface Duo, Galaxy Z Fold/Flip, Pixel Fold, OnePlus Open ----
// clamshell: two stacked screens (or a folded tabletop): picture on top, deck below.
// book: two side-by-side screens: picture left, deck right. tent: one small landscape screen, bigger controls.
// Nothing is placed on the hinge: video, chrome and deck each stay inside their own segment.
const HINGE = 34; // Surface Duo hinge gap in the ?posture= test hook
const deckBox = q("[data-ui=duo-deck]");
const deckFilter = q("[data-ui=deck-filter]");
const deckOn = () => player.dataset.posture === "clamshell" || player.dataset.posture === "book";
const flat = (r) => ({ left: r.left ?? r.x, top: r.top ?? r.y, width: r.width, height: r.height });
function segmentsNow() {
  const raw = window.visualViewport?.segments || window.viewport?.segments || window.getWindowSegments?.() || [];
  return [...raw].map(flat);
}
const media = (s) => matchMedia(s).matches;
const px = (o) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, Math.round(v) + "px"]));
const stacked = (top, bot) => px({ "--seg-top-h": top.height, "--seg-bot-top": bot.top, "--seg-bot-h": bot.height });
const sideBySide = (l, r) => px({ "--seg-left-w": l.width, "--seg-right-left": r.left, "--seg-right-w": r.width });
function detectPosture() {
  const w = innerWidth,
    hh = innerHeight,
    hook = new URLSearchParams(location.search).get("posture");
  // Test hook: the Duo's own geometry, a 34 px hinge between two equal screens.
  if (hook === "clamshell") {
    const top = Math.floor((hh - HINGE) / 2);
    return { name: "clamshell", vars: stacked({ height: top }, { top: top + HINGE, height: hh - top - HINGE }) };
  }
  if (hook === "book") {
    const left = Math.floor((w - HINGE) / 2);
    return { name: "book", vars: sideBySide({ width: left }, { left: left + HINGE, width: w - left - HINGE }) };
  }
  if (hook === "tent") return { name: "tent" };
  const segs = segmentsNow();
  if (segs.length === 2) {
    const [a, b] = segs;
    // Exact segment boxes, whatever the hinge: a Duo's 34 px gap or a Fold's 0 px crease.
    if (b.top >= a.top + a.height) return { name: "clamshell", vars: stacked(a, b) };
    if (b.left >= a.left + a.width) return { name: "book", vars: sideBySide(a, b) };
  }
  // The browser reports the split only to CSS: its env() values place the segments.
  if (media("(vertical-viewport-segments: 2)") || media("(screen-spanning: single-fold-horizontal)")) return { name: "clamshell" };
  if (media("(horizontal-viewport-segments: 2)") || media("(screen-spanning: single-fold-vertical)")) return { name: "book" };
  const folded = navigator.devicePosture?.type === "folded" || media("(device-posture: folded)");
  if (folded) {
    if (w > hh) return { name: "tent" };
    // Tabletop with no segments yet: an even split, no gap.
    const top = Math.floor(hh / 2);
    return { name: "clamshell", vars: stacked({ height: top }, { top, height: hh - top }) };
  }
  if (w > hh && w <= 820 && hh <= 620) return { name: "tent" };
  return { name: null };
}
const SEG_VARS = ["--seg-top-h", "--seg-bot-top", "--seg-bot-h", "--seg-left-w", "--seg-right-left", "--seg-right-w"];
function applyPosture() {
  const { name, vars = {} } = detectPosture();
  for (const k of SEG_VARS) vars[k] ? player.style.setProperty(k, vars[k]) : player.style.removeProperty(k);
  const was = player.dataset.posture;
  if (name) player.dataset.posture = name;
  else delete player.dataset.posture;
  deckBox.hidden = !deckOn();
  if (deckOn()) {
    // The drawer has no place beside a deck.
    closeGuide(false);
    renderDeck();
  } else if (was !== name && document.activeElement?.closest?.("[data-ui=duo-deck]")) player.focus({ preventScroll: true });
}
function renderDeck() {
  fillList(q("[data-ui=deck-list]"), deckFilter.value, "deck-channel", (c) => tune(c));
}
function paintDeck(item, isLive, context) {
  q("[data-ui=deck-title]").textContent = item.Name;
  q("[data-ui=deck-sub]").textContent = context;
  q("[data-ui=deck-live]").hidden = !isLive;
  q("[data-deck=ch-last]").hidden = !lastId;
  const deckLogo = q("[data-ui=deck-now-logo]");
  deckLogo.hidden = !isLive;
  deckLogo.replaceChildren(
    ...(isLive ? [channelLogo(item, "dr-logo", { ui: "deck-now-logo-img" })] : []),
  );
  if (deckOn()) renderDeck();
}
deckFilter.addEventListener("input", renderDeck);
// The pointer events of the deck belong to the deck: no zap swipes start on it.
deckBox.addEventListener("click", (e) => {
  const act = e.target.closest("[data-deck]")?.dataset.deck;
  if (act) deckActs[act]?.();
  wake();
});
for (const t of ["resize", "orientationchange"]) addEventListener(t, applyPosture);
window.visualViewport?.addEventListener("resize", applyPosture);
navigator.devicePosture?.addEventListener("change", applyPosture);
for (const m of [
  "(vertical-viewport-segments: 2)",
  "(horizontal-viewport-segments: 2)",
  "(device-posture: folded)",
  "(screen-spanning: single-fold-horizontal)",
  "(screen-spanning: single-fold-vertical)",
])
  matchMedia(m).addEventListener?.("change", applyPosture);

const actions = {
  toggle,
  golive: goLive,
  "ch-prev": () => zap(-1),
  "ch-next": () => zap(1),
  "ch-last": recall,
  guide: () => (guideOpen() ? closeGuide() : openGuide()),
  "guide-close": () => closeGuide(),
  back: () => seek(-10),
  fwd: () => seek(10),
  mute: toggleMute,
  full: fullscreen,
  qual: () => {
    const m = q(".qual-menu");
    q(".cc .menu").hidden = true;
    m.hidden = !m.hidden;
  },
  cc: () => {
    const m = q(".cc .menu");
    q(".qual-menu").hidden = true;
    m.hidden = !m.hidden;
  },
};
// The deck's own buttons: the same actions, a different attribute so each control is unique on the page.
const deckActs = { ...actions, close: () => stop(), cc: cycleCaptions, qual: cycleQuality };
function cycleCaptions() {
  const tracks = [...video.textTracks];
  const at = tracks.findIndex((t) => t.mode === "showing");
  tracks.forEach((t, i) => (t.mode = i === at + 1 ? "showing" : "disabled"));
  menu();
}
player.addEventListener("click", (e) => {
  const act = e.target.closest("[data-act]")?.dataset.act;
  if (act) actions[act]();
  else if (e.target === video) toggle();
  wake();
});
for (const scrub of player.querySelectorAll(".scrub")) {
  const scrubTo = (e) => {
    const r = scrub.getBoundingClientRect();
    if (video.duration)
      video.currentTime =
        Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * video.duration;
  };
  scrub.addEventListener("pointerdown", (e) => {
    if (live) return;
    scrub.setPointerCapture(e.pointerId);
    scrub.dataset.drag = "";
    scrubTo(e);
  });
  scrub.addEventListener(
    "pointermove",
    (e) => scrub.hasAttribute("data-drag") && scrubTo(e),
  );
  for (const t of ["pointerup", "pointercancel"])
    scrub.addEventListener(t, () => scrub.removeAttribute("data-drag"));
  scrub.addEventListener("keydown", (e) => {
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      seek(e.key === "ArrowRight" ? 5 : -5);
    }
  });
}
player.addEventListener("pointermove", wake);
player.addEventListener("pointerdown", wake);
document.addEventListener(
  "keydown",
  (e) => {
    if (!document.body.dataset.player) return;
    wake();
    const onControl = e.target.closest?.("button, [role=slider]");
    const key = e.key;
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    // Typing in a filter never reaches a player hotkey (g, l, m, f, Space, arrows).
    if (e.target instanceof HTMLInputElement && player.contains(e.target)) return filterKey(e, e.target);
    const rowsOf = guideOpen()
      ? q("[data-ui=drawer-list]")
      : e.target.closest?.("[data-ui=deck-list]");
    if (key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      // The first Escape clears the filter, then puts the guide away; the next one closes the player.
      if (surfing()) cancelSurf();
      else if (guideOpen() && drawerFilter.value) {
        drawerFilter.value = "";
        renderDrawer();
        drawerFilter.focus({ preventScroll: true });
      } else guideOpen() ? closeGuide() : stop();
    } else if (surfing() && key === "Enter") {
      e.preventDefault();
      commitSurf();
    } else if (live && plain && key.toLowerCase() === "g") {
      cancelSurf();
      actions.guide();
    } else if (rowsOf && (key === "ArrowUp" || key === "ArrowDown")) {
      // An open drawer (or the deck's list, once a row has focus) owns the arrows: they walk its rows.
      e.preventDefault();
      const rows = [...rowsOf.querySelectorAll("button")];
      const i = rows.indexOf(document.activeElement);
      const filter = rowsOf === deckBox.querySelector("[data-ui=deck-list]") ? deckFilter : drawerFilter;
      if (key === "ArrowUp" && i <= 0) filter.focus({ preventScroll: true });
      else rows[Math.min(rows.length - 1, i + (key === "ArrowDown" ? 1 : -1))]?.focus();
    } else if (live && plain && !guideOpen() && (key === "ArrowUp" || key === "PageUp")) {
      // Up the list is the previous channel, down the list the next one.
      e.preventDefault();
      surf(-1);
    } else if (live && plain && !guideOpen() && (key === "ArrowDown" || key === "PageDown")) {
      e.preventDefault();
      surf(1);
    } else if (live && plain && key.toLowerCase() === "l") {
      cancelSurf();
      recall();
    } else if (live && plain && (key === "ArrowLeft" || key === "ArrowRight") && !e.target.closest?.(".scrub")) {
      // As on Apple TV, Left or Right on the picture opens the Guide drawer.
      e.preventDefault();
      cancelSurf();
      openGuide();
    } else if (
      (key === "ArrowLeft" || key === "ArrowRight") &&
      !e.target.closest?.(".scrub")
    ) {
      e.preventDefault();
      seek(key === "ArrowRight" ? 10 : -10);
    } else if (!onControl && key === " ") {
      e.preventDefault();
      toggle();
    } else if (!e.metaKey && !e.ctrlKey && key.toLowerCase() === "f")
      fullscreen();
    else if (!e.metaKey && !e.ctrlKey && key.toLowerCase() === "m")
      toggleMute();
  },
  true,
);
// A filter field owns its keys. Escape clears it, then lets go; Down walks the matches; Enter tunes the first one.
function filterKey(e, field) {
  const deck = field === deckFilter;
  const list = q(deck ? "[data-ui=deck-list]" : "[data-ui=drawer-list]");
  const first = () => list.querySelector("button");
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    if (field.value) {
      field.value = "";
      deck ? renderDeck() : renderDrawer();
    } else if (deck) player.focus({ preventScroll: true });
    else closeGuide();
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    first()?.focus();
  } else if (e.key === "Enter") {
    e.preventDefault();
    first()?.click();
  }
}
// ---- touch: swipe up/down zaps, right-to-left opens the guide, left-to-right closes it ----
// Touches that start at a screen edge are left to the browser (Back swipe, Control Center, app switcher).
const EDGE = 32,
  SWIPE = 56;
player.addEventListener("pointerdown", (e) => {
  swipe = null;
  if (!live || e.pointerType === "mouse" || !e.isPrimary) return;
  const inDrawer = !!e.target.closest(".drawer, .drawer-scrim");
  if (!inDrawer && (guideOpen() || e.target.closest(".chrome button, .scrub, .menu, .player-error, .duo-deck"))) return;
  const { clientX: x, clientY: y } = e;
  if (x < EDGE || y < EDGE || x > innerWidth - EDGE || y > innerHeight - EDGE) return;
  swipe = { x, y, inDrawer };
});
player.addEventListener("pointercancel", () => (swipe = null));
player.addEventListener("pointerup", (e) => {
  const s = swipe;
  swipe = null;
  if (!s) return;
  const dx = e.clientX - s.x,
    dy = e.clientY - s.y;
  const across = Math.abs(dx) > Math.abs(dy) * 1.4,
    along = Math.abs(dy) > Math.abs(dx) * 1.4;
  if (guideOpen()) {
    if (s.inDrawer && across && dx > SWIPE) closeGuide();
  } else if (along && Math.abs(dy) > SWIPE) zap(dy < 0 ? 1 : -1);
  else if (across && dx < -SWIPE) openGuide();
});
q("#stop").addEventListener("click", () => stop());
paint();
applyPosture();
