# Check direct play and start Corrosion

**Corrosion never transcodes video or audio and never remuxes on the fly.**
Check each TV app and browser before setup. Keep Jellyfin for devices that need runtime conversion.

## 1. Audit the normal playback path first

Get approval before you inspect a server or library. An agent needs no SSH access.
Run the commands locally. Share only redacted counts. Keep raw logs, paths, names, URLs, IDs and errors private.

- **With Jellyfin**, leave it running. Start with the snapshot and logs below. Then check the media files.
- **Without Jellyfin**, check the [setup requirements](#starting-without-jellyfin-greenfield) and run only the [codec audit](#greenfield-or-no-agent-access-codec-audit).

### Jellyfin snapshot and last 30 days

Create a consistent, checkpointed snapshot of `jellyfin.db` first. Never copy a live WAL-mode database directly, and do not run `sqlite3` against a live WAL file from an account that lacks write permission to its `-shm` file (that fails with `attempt to write a readonly database`). On a Debian package install, run SQLite's online backup as the `jellyfin` service user into a private folder, and check permissions for `/var/log/jellyfin` and `/etc/jellyfin` (typically the `jellyfin` user or `adm` group):

```sh
umask 077
mkdir -p /audit
sudo -u jellyfin sqlite3 /var/lib/jellyfin/data/jellyfin.db ".backup '/audit/jellyfin.db'"
```

Full library auditing and `import` require Jellyfin 10.11+ (`jellyfin.db` with `BaseItems` and `UserData`). Jellyfin 10.10 and earlier split those tables into `library.db`; `scripts/audit.py` reports `schema: "legacy_split"` and still audits accounts, devices and 30-day activity logs. The audit checks the columns of `Users`, `Devices` and `ActivityLogs` before reporting a split schema. Empty or unrecognized snapshots fail without printing a path.

Run [scripts/audit.py](../scripts/audit.py) locally with Python 3 and `ffprobe`. It refuses a non-empty `-wal`, opens the snapshot in immutable read-only mode (no `-shm` written), fails closed if `--logs` is unreadable, walks the full media tree for extensions/symlinks/sidecars, and prints **compact, strictly redacted JSON counts** — never filenames, paths, usernames, device names, URLs, item IDs or raw log lines. Pass `--expect-root` for each media root you plan to configure in `server.json` to catch Docker or mount path mismatches before import. Preserve log modification times when copying `/audit/logs`, and check Jellyfin's log retention (a host keeping fewer than 30 days of logs will undercount transcodes).

```sh
python3 scripts/audit.py \
  --db /audit/jellyfin.db \
  --expect-root /media/Movies \
  --expect-root /media/Shows \
  --logs /audit/logs \
  --days 30 \
  --media /media/Movies \
  --media /media/Shows
```

Each flag (`--db`, `--logs`, `--media`) works alone or together. By default `--max-files 25` probes 25 evenly spaced files **per root** (finishing in seconds on a NAS while `db.streams` and the full-tree walk cover every file); pass `--max-files 0` to probe all files or `--verbose` to include per-profile breakdowns.

Also note five high-level server facts locally (redacted): Jellyfin version and native vs Docker install, Live TV tuner type (M3U vs HDHomeRun) and DVR schedules, reverse proxy and SSO setup, and whether a Corrosion instance already runs on the host.

What the compact report tells you:

- **`db.playback_30d` vs `logs`:** Splits 30-day `VideoPlayback` into `vod`, `live_tv` and `missing_item` alongside `logs.vod` (`video_encode`, `audio_encode_only`, `copy_remux`, `unknown`) and `logs.live_tv`. `no_logs_in_window` means transcode history is unknown, never zero; confirm unknowns [locally](#match-traffic-to-playback).
- **`db.users`, `db.ratings` and `db.streams`:** Counts active accounts, rating caps, multiple admins, disabled users, Live TV/folder/preference restrictions (including `active_folder_restricted`), US vs non-US/unrated Movie/Series ratings, and full-library codec/tag/10-bit/Dolby Vision/bitmap-subtitle counts from `MediaStreamInfos` in milliseconds.
- **`db.items_by_type`, `db.extras` and `db.path_match`:** Flags BoxSets, audio items, DVR recordings, trickplay, media segments, and the `matched`/`unmatched`/`ratio` of `BaseItems.Path` against `--expect-root`.
- **`media`:** Full-tree counts of `indexed_files`, `probed_files`, `unprobed_containers` (`.avi`/`.ts`), `symlinks_skipped`, `unindexed_video_extensions`, `sidecar_subtitles`, `probe_failed`, and a compact `summary` across sampled probes.
- **`signals`:** Lists only non-zero counts (and `true` for `legacy_db_schema` / `no_logs_in_window`) so an evaluator can apply the [decision rubric](#evaluation-rubric-and-gap-worksheet) in seconds.

### Greenfield or no-agent-access codec audit

Without Jellyfin — or to check media files alone — run only `--media` with Python 3 and `ffprobe` on the host that holds the files. The default `--max-files 25` probes 25 strided files per root while counting extensions and symlinks across the full tree. Only share the JSON output.

```sh
python3 scripts/audit.py --media /media/Movies --media /media/Shows
```

`probe_failed` counts unreadable or invalid media files. `indexed_files: 0` gives no evidence; check the root, permissions and `ffprobe` locally.
A codec count cannot prove playback. Test a sample on each device.

### Starting without Jellyfin (greenfield)

1. **Prepare local metadata.** Corrosion does not scrape TMDB or TVDB. Use tinyMediaManager, Radarr or Sonarr to generate `.nfo` files and sidecar artwork.
   - Put `Film.mp4`, `Film.nfo` and `poster.jpg` in `Movies/Film/`.
   - Put `tvshow.nfo` and `poster.jpg` in `Shows/Series/`. Put `S01E01.mp4` and `S01E01.nfo` in its `Season 1/` folder.
   - Check US ratings such as `<mpaa>PG</mpaa>`. A parental rating cap hides unrated or non-US titles and blocks Live TV (`403`).
2. **[Choose an HTTPS hostname](#https-on-a-private-lan-zero-open-ports).** Use your own domain or Tailscale. Set `origin` before you register passkeys.
3. **Choose a player.** For v0.1.0, start with the embedded Web UI or Swiftfin, Infuse or Neptune.
   [Check codecs](#greenfield-or-no-agent-access-codec-audit), then [build](#2-build-and-configure) and skip import.

### Detailed Jellyfin audit (local only)

Use these checks only when `scripts/audit.py` leaves unknowns (for example, to correlate a specific transcode log with a device or inspect proxy traffic).

1. Agree on devices, accounts and permitted files. Use the last 30 days. Record the UTC start, end and gaps.
2. Inspect the schema first. Run the applicable queries below in read-only mode. Adjust column names to match the schema.
3. Compare device activity with proxy and FFmpeg records for the same period.
4. Mark missing evidence as unknown. Complete the rubric before implementation or migration.

Never print credentials, provider URLs, raw headers, request lines, FFmpeg commands or complete database rows. Use local aliases for accounts, devices and files. Keep the alias map private.

```sh
sqlite3 -readonly /audit/jellyfin.db <<'SQL'
PRAGMA query_only=ON;
SELECT m.name, group_concat(p.name)
FROM sqlite_schema m JOIN pragma_table_info(m.name) p
WHERE m.type='table' AND m.name IN
 ('Users','Devices','Permissions','Preferences','ActivityLogs','UserData','TrickplayInfos','MediaSegments','BaseItems')
GROUP BY m.name;
SQL
```

Run each applicable query with the same `sqlite3 -readonly` command. Filter `DateCreated` and `DateLastActivity` to the agreed 30-day UTC window (for example `WHERE DateCreated >= datetime('now', '-30 days')`) when measuring active use rather than all-time totals.

```sql
SELECT rowid, LastActivityDate, MaxParentalRatingScore FROM Users ORDER BY LastActivityDate DESC;
SELECT u.rowid, count(*), max(d.DateLastActivity)
  FROM Devices d JOIN Users u ON d.UserId=u.Id GROUP BY u.rowid;
SELECT u.rowid, a.Type, count(*), max(a.DateCreated)
  FROM ActivityLogs a JOIN Users u ON a.UserId=u.Id
  WHERE a.DateCreated >= datetime('now', '-30 days')
  GROUP BY u.rowid, a.Type;
SELECT u.rowid, sum(s.Played), sum(s.PlaybackPositionTicks>0), sum(s.IsFavorite)
  FROM UserData s JOIN Users u ON s.UserId=u.Id GROUP BY u.rowid;
SELECT Type, count(*) FROM BaseItems GROUP BY Type;
SELECT OfficialRating, count(*) FROM BaseItems
  WHERE Type LIKE '%Movie' OR Type LIKE '%Series' GROUP BY OfficialRating;
SELECT Kind, Value, count(*) FROM Permissions GROUP BY Kind, Value;
SELECT Kind, count(*) FROM Preferences WHERE trim(coalesce(Value,'')) NOT IN ('','false','False') GROUP BY Kind;
SELECT count(*) FROM TrickplayInfos;
SELECT count(*) FROM MediaSegments;
```

### Match traffic to playback

1. Filter proxy records by Jellyfin host and time. Separate scanners, probes, other hosts and failed sign-ins from authenticated playback.
2. Discard query strings and fragments in memory. Replace item, user and session IDs with placeholders. Group by method, route, status and known User-Agent family. Count requests and sum response bytes.
3. Compare successful `/Videos/{id}/stream` bytes with HLS playlist and segment bytes. Include 206 responses. Separate live channel IDs, `/LiveTv/*`, live playlists, `/LiveStreams/Open` and `/LiveStreams/Close`. HLS alone does not prove transcoding.
4. Inspect each `FFmpeg.*.log` locally. Match its UTC interval, input file and output session to playback events and device records. Confirm the exact device and file in the private map. Mark ambiguous matches unknown.
5. Check stream mapping and output codecs. A video encoder indicates video transcoding. Video copy with an audio encoder indicates audio conversion. Copy of both streams indicates remux or passthrough. Classify live input separately.

Direct LAN traffic on `:8096` can bypass nginx. Short rotation and missing MediaBrowser headers can hide clients. Get separate approval before any logging change. Collect sanitized JSON at the application or all ingress points for a representative period. Capture only time, normalized route, method, status, bytes, client family, device alias and version. Extract allowlisted fields in memory. Discard Authorization, cookies, query strings including `api_key`, tokens, bodies and provider URLs **before storage**. Verify redaction with synthetic values.

### Evaluation rubric and gap worksheet

Keep the evaluation brief short (one screen, ~25–35 lines). Finish Phase 1 with one clear verdict before building, remuxing or touching live hosts:

| Verdict | When it fits |
|---|---|
| **Worth testing alongside Jellyfin before migrating** | Primary devices direct-play the library (minimal 30-day VOD video transcodes) and no hard blockers apply to target users. Trial Corrosion on one TV alongside Jellyfin for faster start, browse and Live TV before cutting over completely. |
| **Remux first, then test alongside Jellyfin** | Mismatches are container, audio or tag-only (MKV on Apple/Web, DTS/TrueHD/AC-3 without AAC 2.0, `hev1` HEVC MP4s, `.avi`/`.ts` without NFO) and video codecs already match target devices. |
| **Stay on Jellyfin** | Required users or devices hit hard blockers: mandatory per-folder or tag VOD isolation for active accounts, pervasive runtime video transcoding (e.g. AV1/10-bit H.264 on unsupported hardware), required Live TV DVR/HDHomeRun, or non-US parental ratings on capped accounts without converting ratings. |

Map non-zero `signals` from `scripts/audit.py` in context (weigh counts against library/account totals):

| Signal | Impact | Action |
|---|---|---|
| `legacy_db_schema` | Jellyfin 10.10 or older splits `library.db`; `import` requires Jellyfin 10.11+ unified `jellyfin.db`. | Upgrade Jellyfin to 10.11+ before importing, or start fresh with `.nfo` metadata. |
| `no_logs_in_window` / `unknown_logs` | Missing, short-retention or ambiguous FFmpeg logs; transcode rate is unknown, not zero. | Check log retention and permissions, or test playback directly on one device. |
| `folder_restricted_users` / `active_folder_restricted_users` / `preference_restricted_users` | Corrosion has no per-folder or tag VOD isolation; `import` blocks Live TV on restricted accounts but exposes all VOD folders. | Hard blocker if active accounts must stay isolated to specific folders; otherwise confirm household acceptability. |
| `live_tv_restricted_users` | Accounts with channel or Live TV restrictions lose Live TV entirely on import (no per-channel allowlists). | Confirm whether those accounts need specific channels or none at all. |
| `disabled_users` / `multiple_admins` | `import` skips disabled accounts and does not copy Jellyfin admin flags. | Not blockers; re-grant extra administrators in `#/admin` after import. |
| `non_us_ratings_with_capped_users` / `unrated_with_capped_users` | Capped users cannot see non-US or unrated movies/series. | Add US `<mpaa>` ratings in `.nfo` or Jellyfin before moving capped accounts. |
| `path_mismatch_unmatched` | `import` matches by exact absolute path (check `path_match.ratio`: 1 stale item in 8,000 is noise; low ratio means a Docker/host mount mismatch). | Align `movies`/`shows` paths with Jellyfin before running `import`. |
| `vod_video_transcodes` / `live_tv_transcodes` / `av1_or_vc1` / `h264_10bit` | Runtime video encoding or codecs many TVs reject. | Correlate device and file; upgrade the player or stay on Jellyfin for those clients. |
| `vod_audio_only_transcodes` / `hev1_tags` / `unprobed_containers` | Container, audio or tag mismatch (or `.avi`/`.ts` lacking `.nfo` streams). | Plan an off-peak dry run of `remux-direct-play.sh` on staged copies. |
| `symlinks_skipped` / `unindexed_video` / `probe_failures` | Symlinks (`O_NOFOLLOW`), `.wmv`/`.mpg`/`.m2ts`/`.iso` files and corrupt files are skipped or unprobed. | Replace symlinks with real mounts/hardlinks, remux unindexed files, or check bad files. |
| `bitmap_only_subtitles` / `non_vtt_srt_sidecars` | Sidecar `.srt`/`.vtt` and embedded text subs work as is; files with only PGS/VobSub have no `DeliveryUrl` and sidecar `.ass`/`.ssa` are skipped. | Add `.srt`/`.vtt` replacements (or OCR) only for files that lack a text subtitle track and need captions. |
| `boxsets` / `audio_items` / `dvr_recordings` | Collections, music libraries and Live TV DVR recordings stay out of Corrosion. | Confirm whether household relies on them or handles music elsewhere (e.g. Navidrome). |

Use one row per observed behavior to track remaining unknowns against [FEATURES.md](../FEATURES.md). Mark each requirement supported, blocked or unknown.

| Record | Evidence to enter | Decision or test |
|---|---|---|
| Client and version | Device alias, active routes, methods, status | Replay both route shapes locally |
| Playback | File alias, container, video, audio, subtitle, FFmpeg mode | Direct play, hardware upgrade, offline remux or `NoCompatibleStream` |
| Live TV | TS or HLS, peak slots, channel IDs, guide priority | Map channels and inject provider failures |
| Access | Sign-in method, rating cap, folder/tag rules, watch counts | Verify each account and device |
| Other features | Actual requests, missing periods | Require, defer or collect more evidence |

Remux changes the container. It cannot add HEVC or 10-bit H.264 support to a device. For a small gap, follow [CONTRIBUTING.md](../CONTRIBUTING.md). Keep Jellyfin available for unsupported playback.

### Preparing a direct-play library (optional ingest remux)

Corrosion performs no transcoding and no on-the-fly remuxing. It sends each file as stored. Prepare files once at ingest so every player direct-plays them.

Recommended target profile:

- `.mp4` container with `-movflags +faststart`, so the index sits at the front and seeking starts at once.
- Video copied, never re-encoded. Tag HEVC as `hvc1`, which Apple and browser players require. Omit the tag for H.264.
- Keep compatible surround audio or convert it to E-AC-3. Include a stereo AAC track at 192 kbps for browsers. `PlaybackInfo` returns the first audio stream that fits the client's `DirectPlayProfiles`, so a browser without AC-3 support plays the AAC track and a TV app plays the surround track. It skips commentary tracks when the file has a non-commentary track. If no film track fits, it returns `NoCompatibleStream`. A client can still request a compatible commentary track by its index.
- Text subtitles embedded in the file or as external `.srt` or `.vtt` files beside the video. Corrosion converts embedded SubRip, ASS/SSA, WebVTT and `mov_text` tracks and `.srt` files to WebVTT on request, and caches embedded results in `subtitle-cache` beside the state file. The script omits PGS bitmap subtitles. Use OCR or obtain replacement text subtitles.

Save this script as `remux-direct-play.sh`. It passes `shellcheck`. It makes a dry run by default and writes files only with `APPLY=1`. It copies video. Audio conversion still uses CPU time.

During a side-by-side trial, do not run it in place on the library Jellyfin serves. The `.mkv` to `.mp4` rename breaks Jellyfin paths and watch state. Copy a small pilot sample into a separate staging folder first.

```sh
#!/usr/bin/env bash
# remux-direct-play.sh FILE...  Remux to a direct-play MP4 with no video re-encode.
# Dry run by default. Set APPLY=1 to write. Originals move under ARCHIVE_DIR, never rm.
set -euo pipefail

APPLY="${APPLY:-0}"
ARCHIVE_DIR="${ARCHIVE_DIR:-/srv/media/.remux-archive}"
FASTSTART_MAX_BYTES="${FASTSTART_MAX_BYTES:-8589934592}" # 8 GiB. faststart rewrites the file once.

# Re-exec at idle CPU and I/O priority so live playback and NAS I/O keep their share.
if [ -z "${REMUX_NICED:-}" ]; then
  export REMUX_NICED=1
  if command -v ionice >/dev/null 2>&1; then exec nice -n 19 ionice -c 3 "$0" "$@"; fi
  exec nice -n 19 "$0" "$@"
fi

log() { printf '%s\n' "$*" >&2; }
probe() { ffprobe -v error -select_streams "$2" -show_entries stream="$3" -of csv=p=0 "$1"; }

remux_one() {
  local in="$1" dir base stem ext out tmp
  dir=$(cd -- "$(dirname -- "$in")" && pwd); base=$(basename -- "$in"); stem="${base%.*}"; ext="${base##*.}"
  out="$dir/$stem.mp4"; tmp="$dir/.remux.$stem.mp4" # dotfiles stay out of the Corrosion scan

  local vcodec vtag
  vcodec=$(probe "$in" v:0 codec_name); vtag=$(probe "$in" v:0 codec_tag_string)
  case "$vcodec" in
    h264|hevc) ;;
    av1) log "SKIP $in: AV1 video. Most TV apps and Safari refuse it."; return 0 ;;
    *) log "SKIP $in: video codec $vcodec is not H.264 or HEVC"; return 0 ;;
  esac
  if [ -e "$out" ] && [ "$out" != "$in" ]; then log "SKIP $in: $out exists"; return 0; fi

  # Audio: copy aac/ac3/eac3, convert other surround to E-AC-3 640k, add AAC 2.0 if none exists.
  local -a args=(-map 0:v:0 -c:v copy)
  [ "$vcodec" = hevc ] && args+=(-tag:v hvc1)
  local acodecs a i=0 has_aac=0 convert=0
  acodecs=$(probe "$in" a codec_name)
  while IFS= read -r a; do
    [ -n "$a" ] || continue
    args+=(-map "0:a:$i")
    case "$a" in
      aac) has_aac=1; args+=("-c:a:$i" copy) ;;
      ac3|eac3) args+=("-c:a:$i" copy) ;;
      dts|truehd|flac|pcm*|mlp|opus|vorbis) convert=1; args+=("-c:a:$i" eac3 "-b:a:$i" 640k) ;;
      *) log "SKIP $in: audio codec $a has no MP4 mapping"; return 0 ;;
    esac
    i=$((i + 1))
  done <<<"$acodecs"
  if [ "$i" -eq 0 ]; then log "SKIP $in: no audio stream"; return 0; fi
  if [ "$has_aac" -eq 0 ]; then args+=(-map 0:a:0 "-c:a:$i" aac "-ac:a:$i" 2 "-b:a:$i" 192k); fi

  # Compliant already: MP4, H.264 or hvc1 HEVC, an AAC track, no audio to convert.
  if [ "$ext" = mp4 ] && [ "$has_aac" -eq 1 ] && [ "$convert" -eq 0 ] \
     && { [ "$vcodec" = h264 ] || [ "$vtag" = hvc1 ]; }; then
    log "OK   $in: already direct-play"; return 0
  fi

  # Subtitles: first text track to a .srt sidecar. Explicit -map keeps bitmap tracks out of the MP4.
  local sidx srt=""
  sidx=$(probe "$in" s codec_name | grep -nE '^(subrip|ass|ssa|webvtt|mov_text)$' | head -n1 | cut -d: -f1 || true)
  if [ -n "$sidx" ] && [ ! -e "$dir/$stem.srt" ]; then srt="$dir/$stem.srt"; fi

  local size
  size=$(stat -c %s -- "$in" 2>/dev/null || stat -f %z -- "$in")
  if [ "$size" -le "$FASTSTART_MAX_BYTES" ]; then
    args+=(-movflags +faststart)
  else
    log "NOTE $in: over FASTSTART_MAX_BYTES. faststart skipped to avoid a second full copy."
  fi

  if [ "$APPLY" != 1 ]; then
    log "PLAN $in -> $out${srt:+ + $srt}"
    log "     ffmpeg -i IN ${args[*]} OUT"
    return 0
  fi

  if ! ffmpeg -nostdin -v error -y -i "$in" "${args[@]}" "$tmp"; then
    rm -f -- "$tmp"; log "FAIL $in: ffmpeg error. Original untouched."; return 1
  fi
  if [ -n "$srt" ]; then
    ffmpeg -nostdin -v error -y -i "$in" -map "0:s:$((sidx - 1))" -c:s srt "$srt" || log "WARN $in: subtitle extract failed"
  fi

  # Verify one video stream and a positive duration.
  local dur
  dur=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$tmp")
  if [ -z "$(probe "$tmp" v:0 codec_name)" ] || ! awk -v d="$dur" 'BEGIN{exit !(d>0)}'; then
    rm -f -- "$tmp"; log "FAIL $in: output failed verification. Original untouched."; return 1
  fi

  # Archive under the original's absolute path so equal basenames never collide. Fail closed.
  local arch="$ARCHIVE_DIR/${dir#/}/$base"
  if [ -e "$arch" ]; then rm -f -- "$tmp"; log "FAIL $in: $arch exists. Original untouched."; return 1; fi
  mkdir -p -- "$(dirname -- "$arch")"
  if ! mv -- "$in" "$arch"; then rm -f -- "$tmp"; log "FAIL $in: archive move failed. Original untouched."; return 1; fi
  if [ -e "$in" ] || [ -e "$out" ]; then
    log "FAIL $in: target still occupied. Output left at $tmp, original at $arch."; return 1
  fi
  mv -- "$tmp" "$out"
  log "DONE $out"
}

if [ "$#" -eq 0 ]; then log "usage: APPLY=1 $0 FILE..."; exit 64; fi
if ! command -v ffmpeg >/dev/null || ! command -v ffprobe >/dev/null; then log "ffmpeg and ffprobe required"; exit 69; fi
[ "$APPLY" = 1 ] || log "DRY RUN. Set APPLY=1 to write files."
status=0
for f in "$@"; do remux_one "$f" || status=1; done
exit "$status"
```

What the script does:

- Runs at idle CPU and I/O priority with `nice -n 19` and `ionice -c 3`, so live playback and NAS traffic keep their share.
- Copies video with `-c:v copy`, tags HEVC as `hvc1` and skips AV1 with a clear message.
- Copies `aac`, `ac3` and `eac3` audio. Converts `dts`, `truehd`, `flac` and PCM to E-AC-3 at 640 kbps. Appends a 2.0 AAC track at 192 kbps when no AAC stream exists. Check existing AAC tracks for stereo support.
- Skips files that already are MP4 with H.264 or `hvc1` HEVC and an AAC track.
- Adds `-movflags +faststart` for files up to 8 GiB. Larger files skip it, because faststart writes the file a second time. Raise `FASTSTART_MAX_BYTES` when temp disk space allows.
- Extracts the first text subtitle track to a `.srt` sidecar. Bitmap subtitles never enter the MP4.
- Writes to a hidden `.remux.*.mp4` file, which the Corrosion scan ignores. Verifies one video stream and a positive duration with `ffprobe`. Moves the original under `ARCHIVE_DIR` at its full source path, so two `S01E01.mkv` files from different folders never collide. Fails closed if the archive path or the target is occupied. Then moves the verified MP4 into place. The script never runs `rm` on an original.

Run the dry run on a few files first, then with `APPLY=1`:

```sh
./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
APPLY=1 ARCHIVE_DIR=/srv/archive ./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
```

Wire the script into a Radarr or Sonarr post-import hook, or port the same steps into a Tdarr, FileFlows or Unmanic flow. Delete archived originals only after the output plays on every device.

## 2. Build and configure

On x86-64 Linux, install stable Rust, a C compiler and `musl-tools`. Run from the repository root.
For other build hosts, see the [cross-build instructions](../README.md#reproduce-the-measurements).

```sh
rustup target add x86_64-unknown-linux-musl
export CARGO_BUILD_TARGET=x86_64-unknown-linux-musl
```

Choose **one** command. Each command replaces the previous executable.

| Required capability | Build |
|---|---|
| Core only | `cargo build --release --locked --no-default-features` |
| Live TV | `cargo build --release --locked --no-default-features --features live-tv` |
| OpenID Connect | `cargo build --release --locked --no-default-features --features oidc` |
| Import only | `cargo build --release --locked --no-default-features --features jellyfin-import` |
| Live TV and OpenID Connect | `cargo build --release --locked --no-default-features --features live-tv,oidc` |
| All three islands | `cargo build --release --locked` |

For a temporary import build, append `,jellyfin-import` to your feature list. After import, rebuild without it.

```sh
BIN=target/x86_64-unknown-linux-musl/release/corrosion
umask 077
mkdir -p "$HOME/.config/corrosion"
CFG="$HOME/.config/corrosion/server.json"
```

For a native development build, run `unset CARGO_BUILD_TARGET` and `cargo build --locked` and set `BIN=target/debug/corrosion`. On Homebrew, first run `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`.

Create `$CFG` in a private editor. Use mode 0600. Replace the empty API key with at least 32 random bytes from a password manager. Give the service account a private, writable state directory and read-only media access. Corrosion writes `state.json` and the library index `state.json.library` in that directory with mode 0600.

```json
{
  "listen": "127.0.0.1:8097",
  "origin": "https://tv.example.com",
  "state": "/var/lib/corrosion/state.json",
  "api_key": "",
  "movies": ["/media/Movies"],
  "shows": ["/media/Shows"],
  "tuner": {
    "playlists": [], "guides": [], "mapping": {"station": "guide-id"},
    "slots": 1, "user_agent": "Corrosion", "deadline_ms": 5000, "idle_ms": 18000,
    "allow_http_stream_redirects": false
  },
  "oidc": null
}
```

- Corrosion reads a JSON configuration file. It has no environment overrides. `BIN` and `CFG` are shell variables. Keep secrets out of Git, arguments, shell history and logs.
- For Core, omit both `tuner` and `oidc`. The inactive example also works in every build.
- With `live-tv`, enter private M3U URLs in `playlists`. Enter XMLTV URLs in `guides` in priority order. Map each M3U `tvg-id` to an XMLTV channel ID. The M3U `group-title` becomes the channel category in the guide. Set the shared slot limit. An administrator can change it later from **Account → Server**. Use MPEG-TS or unencrypted HLS with TS segments. Guides may be gzipped (`.xml.gz` or `Content-Encoding: gzip`) and may hold a `<!DOCTYPE>`. Limits: 1 GiB decoded, 512 MiB on the wire.
- Leave `allow_http_stream_redirects` at `false`. Set it to `true` only when a provider's HTTPS stream URLs redirect to plain-HTTP edge servers and streams fail with a redirect error. Playlists and guides never follow such a redirect.
- Use the public HTTPS origin without a trailing slash. The origin host is the passkey RP ID. Keep it stable. If you previously omitted `origin`, set it explicitly to your existing HTTPS origin before upgrading. The fallback is now `https://tv.example.com`.
- With `oidc`, replace `null` with the object below. Set the discovery issuer, client ID and optional client secret privately. Register `https://tv.example.com/auth/oidc/callback` with the provider. Map each verified `sub` to an existing Corrosion user ID from **Account → Users**. Restart after configuration changes.

```json
{"issuer":"<issuer HTTPS URL>","client_id":"corrosion","client_secret":null,"subjects":{"example-subject":"local-user-id"}}
```

### Automatic scans and genre rules

Both settings are optional. Add either or both to the server configuration.

```json
{
  "scan_interval_seconds": 900,
  "genre_rules_file": "/etc/corrosion/genres.json"
}
```

A positive interval of at least 60 seconds enables automatic library scans. Zero disables the timer. The timer waits for the interval after each scheduled scan and skips a tick if another scan is running. Startup and explicit refreshes work independently. Put manual additions in a configured library. TV episodes need a series folder.

Keep the rules file private. Restart after changing it. A missing or invalid configured file prevents startup. This example uses fictional titles.

```json
{
  "overrides": [{"kind":"Series","title":"City Clinic","year":2021,"genre":"Medical"}],
  "assignments": [{"kind":"Movie","title":"Far Away","year":2020,"genre":"Adventure"}],
  "rules": [
    {"genre":"Family","all":["Family","Animation"]},
    {"genre":"Mystery","any":["Mystery"],"phrases":["private detective"]},
    {"genre":"Comedy","any":["Comedy"]}
  ],
  "fallback":"Unclassified"
}
```

1. Overrides take priority over saved assignments. Both match type, normalized title and year. If a year is unavailable, the title must have only one match for that type.
2. The first matching rule wins. All tags in `all` must match. If you also specify `any` or `phrases`, at least one of those tags or phrases must match. Phrases match whole words in the title or overview. Rules never learn from earlier picks.
3. If a movie loses its tags after a container change, the previous genre can fill a gap when the directory, file stem and title still match and the years agree when known. Otherwise unmatched items use the fallback. Each scan checks again.

Corrosion applies the result to browsing and search. It leaves media, NFO files, parental ratings and source genres intact. Remove the rules setting and restart to restore source genres.

## 3. Import once and run

For a new installation, skip directly to the server command. Import requires `jellyfin-import` and a Jellyfin 10.11+ unified `jellyfin.db` snapshot.

1. Stop Corrosion before import. Back up its state. Keep the exact same absolute media paths as Jellyfin (verify with `scripts/audit.py --db ... --expect-root ...` first, especially if Jellyfin runs in Docker).
2. Check for `Users(Id,Username,MaxParentalRatingScore)`, `UserData(UserId,ItemId,Played,PlaybackPositionTicks,IsFavorite)` and `BaseItems(Id,Path,Type)`. Use a consistent WAL-checkpointed snapshot. Skip import for a new installation.
3. Run the import once. Pass `METADATA_DIR` when importing from a snapshot copied outside Jellyfin's `data` folder (otherwise `%MetadataPath%` resolves under the snapshot's parent and artwork counts as `artwork_missing`). It opens the source read-only and writes users and matched watch state to Corrosion. A missing rating column stops the import. Corrosion matches movies, episodes, series and seasons by type and exact path, combines played and favorite flags across `CustomDataKey` values, and keeps the furthest resume position. Each unmatched user and item pair adds one to `skipped`. The import skips disabled accounts (`skipped_disabled`) and does not copy Jellyfin administrator flags (re-grant extra admins in `#/admin`). An account without full Live TV, channel or folder access gets Live TV denied (`live_tv_restricted`, `folder_restricted`), while all VOD folders remain visible. Blocked tags, allowed tags or blocked unrated items count in `preference_restricted`. Compare the reported counts with the audit.
4. Start one instance. Keep the state file private. Recreate device access, re-grant any extra administrators in `#/admin`, and verify rating caps before sign-in.

```sh
"$BIN" "$CFG" import /audit/jellyfin.db /audit/metadata
```

Omit `/audit/metadata` only when `jellyfin.db` still sits in Jellyfin's `data` folder beside `metadata`.
The report includes `meta_items`, `artwork_copied` and `artwork_missing`. The import also runs the metadata step below.

### Import metadata and artwork

The `import-metadata` command is repeatable and requires `jellyfin-import`. It copies artwork and imports titles, official ratings, overviews, production years, genres, episode and season numbers and Jellyfin `BlurHash` values. It writes `<state>.meta` beside the state file, for example `state.json.meta`. It never touches `state.json`, users, devices or watch state, so it is safe beside a running server. The server applies the result on its next scan.

```sh
"$BIN" "$CFG" import-metadata /audit/jellyfin.db /audit/metadata
```

- `METADATA_DIR` is the Jellyfin `metadata` folder. Omit it when `jellyfin.db` still sits in the Jellyfin `data` folder beside `metadata`.
- Only items under a configured `movies` or `shows` root import. Artwork copies into `<state_dir>/artwork` with mode 0700. A referenced file that is missing, a symlink, larger than 25 MiB or outside the metadata folder and library roots counts in `artwork_missing`.
- A WAL-mode database needs a writable folder for its `-shm` file. A snapshot in a read-only folder opens as immutable. Checkpoint the WAL before you copy the snapshot. A snapshot with a non-empty `-wal` file is refused.
- A database that matches nothing leaves the earlier `.meta` file in place.

Start the server with the selected build.

```sh
"$BIN" "$CFG" 2>>"$HOME/.config/corrosion/requests.jsonl"
```

The server binds at once and serves from the saved `state.json.library` index. It scans the library in the background. `GET /health` returns `{"healthy":true,"scanning":true}` until the scan ends. With configured playlists, it refreshes tuner data every four hours. For an approved deployment, supervise the same command with a service manager.

Leave the systemd memory limit unset by default. Image decodes are capped and the disk thumbnail cache holds at most 256 MiB, but a large library and many Live TV viewers raise the working set. On a shared host, set `MemoryHigh=` and `MemoryMax=` scaled to the library size, then check `systemctl status` for OOM kills during a full scan.

## 4. Run beside Jellyfin

If you use Jellyfin, keep it on its existing address. Use a separate HTTPS hostname for Corrosion.

### HTTPS on a private LAN (zero open ports)

Choose your final hostname and set `origin` in `server.json` before you register passkeys.
Corrosion uses the hostname in `origin` as the WebAuthn relying party ID (`rpId`).
Each passkey binds to that ID. If you change the hostname, users must register new passkeys.

Passkeys require an HTTPS hostname with a trusted certificate.
Neither `http://192.168.1.50:8097` nor `https://192.168.1.50` works.
In Safari and Chrome, bypassing a self-signed certificate warning does not establish trust for passkeys.
Both options keep your router ports closed. Replace the example hostname and LAN address with your own.

#### Option A. Use your own domain and DNS-01 (recommended for households)

Every device on home Wi-Fi can connect without a VPN client, including Apple TV, Roku, children's phones and guests' devices.

1. Point the `A` record for `tv.example.com` to `192.168.1.50` in your router, Pi-hole or AdGuard Home.
   If your network permits public records with private addresses, you can use public DNS.
2. Set `"origin": "https://tv.example.com"` in `server.json`.
3. Install Caddy with the DNS module for your public DNS provider.
   This example uses `caddy-dns/cloudflare`. Give the Caddy service a `CF_API_TOKEN` with `Zone.Zone:Read` and `Zone.DNS:Edit` for this zone only.
4. Add this site to your `Caddyfile`. With approval, reload Caddy.
   Caddy uses DNS-01 to get and renew a Let's Encrypt certificate without inbound HTTP or HTTPS traffic.

   ```caddyfile
   tv.example.com {
       tls {
           dns cloudflare {env.CF_API_TOKEN}
       }
       log {
           output discard
       }
       @compressible not path /auth/* /QuickConnect/*
       encode @compressible gzip
       reverse_proxy 127.0.0.1:8097 {
           header_up X-Corrosion-Public 1
           header_up X-Real-IP {remote_host}
           flush_interval -1
       }
   }
   ```

Caddy discards access logs to protect `LiveStreamId`. The `flush_interval -1` setting disables buffering for Live TV.

For nginx, install the Certbot DNS plugin for your provider. Replace `<provider>` in `certbot certonly --dns-<provider> -d tv.example.com`.
Use the certificate and key with the nginx configuration below.

#### Option B. Use Tailscale HTTPS ($0 domain cost)

Use `https://tv.example-tailnet.ts.net` in browsers and for one-time TV setup. The example hostname has 25 characters.
Every device, including Apple TV and children's phones, must run Tailscale and stay on the tailnet.

**Do not point `tailscale serve` directly at `http://127.0.0.1:8097`.**
It connects over loopback without `X-Corrosion-Public: 1` or a per-client `X-Real-IP`.
Corrosion then treats tailnet clients as local callers.

1. Enable MagicDNS and HTTPS Certificates in Tailscale.
2. Use your server's full Tailscale hostname in `server.json`, for example `"origin": "https://tv.example-tailnet.ts.net"`.
3. Terminate TLS on the server with one of these proxies. Keep both proxy headers. Disable access logs. Disable compression on `/auth/` and `/QuickConnect/`.
   - **For nginx**, run `tailscale cert tv.example-tailnet.ts.net`. Use the resulting `.crt` and `.key` files with the nginx configuration below.
     The Let's Encrypt certificate expires after 90 days. Use cron or a systemd timer to renew it and reload nginx before expiry.
   - **For Caddy**, replace the hostname in the Caddyfile above. Remove the `tls` block.
     Give Caddy permission to fetch certificates from `tailscaled`. Tailscale renews them automatically.

### Proxy rules and nginx configuration

Keep default request logs off for this host. The HLS `LiveStreamId` query value grants access until the lease closes or expires. Keep query strings and request bodies out of logs. Use the application telemetry below.

Set both `X-Corrosion-Public` and `X-Real-IP` before or with this release. `X-Corrosion-Public` marks public traffic. Corrosion rejects the master `api_key` and `/auth/bootstrap` on marked requests, so the key works on loopback only. `X-Real-IP` sets the client address for per-client rate limits on `/auth/` and `/QuickConnect/Initiate`. Corrosion trusts `X-Real-IP` only from loopback with `X-Corrosion-Public` set.

Compress JSON, scripts, styles and SVG. Keep compression off on `/auth/` and `/QuickConnect/`, where responses carry codes and tokens.

```nginx
# /etc/nginx/snippets/corrosion-proxy.conf
access_log off;
proxy_pass http://127.0.0.1:8097;
proxy_http_version 1.1;
proxy_set_header Host $host;
proxy_set_header X-Forwarded-Proto https;
proxy_set_header X-Corrosion-Public 1;
proxy_set_header X-Real-IP $remote_addr;
proxy_buffering off;
proxy_read_timeout 120s;
# Browsers stop reading a movie stream once they buffer ahead. The 60 s default drops them mid-title.
send_timeout 10m;
```

```nginx
# inside the tv.example.com server block
gzip on;
gzip_min_length 1024;
gzip_types application/json text/javascript application/javascript text/css image/svg+xml;

location ~ ^/(auth|QuickConnect)/ {
    gzip off;
    include snippets/corrosion-proxy.conf;
}
location / {
    include snippets/corrosion-proxy.conf;
}
```

### Register the first administrator and test playback

- `/auth/bootstrap` and `POST /auth/setup-code` work on loopback only. Both close permanently after the administrator registers a passkey.
- An HTTPS origin sets the `__Host-session` cookie. Browser sessions end after 30 idle days.

1. If you use nginx, get approval and run `nginx -t` before reload. Check `GET /health` through your HTTPS origin.
2. Register the first administrator passkey with a one-time setup code. The code is `XXXXX-XXXXX`, lasts 24 hours, allows five wrong attempts and is stored only as a digest. Before the first start, mint it offline on the server:

   ```sh
   "$BIN" "$CFG" setup-code
   ```

   The command refuses to run while the server listens. While the server runs, mint it on loopback with the API key instead. Put the key in `API_KEY` from a private source.

   ```sh
   curl -fsS -X POST http://127.0.0.1:8097/auth/setup-code -H "X-Emby-Token: $API_KEY"
   ```

   The response has `code`, `expires_in` and `url` as `/#setup`. A new code replaces the old one. Open `https://tv.example.com/#setup`, enter the code and select **Create passkey**. Hyphens, spaces and case do not matter. Success signs in as `admin` with `__Host-session` and closes `/auth/bootstrap` and setup codes permanently. Sign out and test **Use passkey** with account name `admin`. The sign-in screen shows **First-time setup** only while a code is active.

   A loopback invite still works as an alternative. The administrator `Id` is `fe33aa1c45244eff8b212fe6dbd319cb` on every installation, including one with an import. Confirm it with `GET /Users/Me`.

   ```sh
   curl -fsS http://127.0.0.1:8097/Users/Me -H "X-Emby-Token: $API_KEY"
   curl -fsS -X POST http://127.0.0.1:8097/account/invites \
     -H "X-Emby-Token: $API_KEY" -H 'Content-Type: application/json' \
     -d '{"user_id":"fe33aa1c45244eff8b212fe6dbd319cb"}'
   ```

   The response has `token` and `url` as `/#invite=<token>`. The invite works once and expires after 24 hours. Open `https://tv.example.com/#invite=<token>` and select **Create passkey**.
3. Create or select a user under `#/admin` (**Admin → Users**). Set the rating cap and grant administrator access where needed. Send a passkey invite as described below. The browser accepts passkeys or optional OIDC through **Single Sign-On**. After upgrade, sign in again on devices with older sessions that lack a sign-in method or a link to their app password. Existing app passwords still work.
4. Point one TV at the new origin. Select **Quick Connect**. Enter its six digits under **Account → Connect a TV → TV Code** within five minutes. Select **Preview TV**. Check the app and device. As administrator, select the TV profile. Select **Approve TV**. For other clients, generate a separate app password and enter the account name and password.
5. Test browse, seek, subtitles, resume and disconnect. Use the **Search** tab with a misspelled title and the **A–Z** row with the D-pad. If you enabled Live TV, test channel changes and channel logos. Check `#/admin` (**Server**) for sessions, tuner use and guide health. Set **Max streams** there when the provider limit changes. It takes effect for new tunes and never interrupts a stream in progress. Use **Refresh library** or **Refresh guide** there as needed. In the Apple apps, administrators find **Refresh channels** under **Settings → Server**.

### Invite a user or recover access

1. As administrator, send `POST /account/invites` with the existing account ID in `user_id`. Only the creation response includes the token and relative `url`.
2. Add the public origin to `url`. Send the link privately. The recipient opens it, checks the account name and selects **Create passkey**. The browser clears the link fragment and sends the token only in JSON request bodies. Success signs in that user. Existing passkeys stay valid.
3. Use `GET /account/invites` to list active invites. Use `DELETE /account/invites/{id}` to revoke one. Each link works once and expires after 24 hours or a server restart. The server accepts up to 128 active invites.

### Connect a TV

- Preview the device, app, version and expiry with `GET /account/quickconnect/{code}`. Each user can preview ten times per minute. Ten failed approvals in a minute block further attempts for the rest of that minute. Signing in again does not reset either limit. Check the device before approval.
- Send `POST /QuickConnect/Authorize?Code={code}`. The TV uses your profile by default. Only an administrator can send another profile ID in the JSON field `user_id`. The web picker shows chips up to 8 users and a searchable combobox above that. The combobox calls `GET /account/users?q=&limit=&offset=`, which scales to 1,000 or more users.
- For a client without Quick Connect, use **Account → Connect a TV → App Password**. Enter the device label and select the user. Copy the password exactly: three groups of three lowercase characters with hyphens (`xxx-xxx-xxx`). The password excludes `i`, `l`, `o`, `0` and `1`. It works only for native Jellyfin sign-in.
- Check `GET /account/devices` for `device_label`, `created_at` and `last_used_at`. A password record has `App` set to true. Its `connected` flag is true while at least one session uses the password. The `ever_connected` flag records past use. Remove a session to disconnect one client. Remove the password to revoke all its sessions and stop their Live TV streams immediately.
- Administrators can check `GET /Sessions` for active playback. Both endpoints include the app, device, username, sign-in method, last activity and current title.

### Verify each device

```sh
LOG="$HOME/.config/corrosion/requests.jsonl"
jq -Rr 'fromjson? | select(.status == 404 or .reason != null) |
  [.client,.version,.method,.route,.status,.reason] | @tsv' "$LOG" | sort | uniq -c
```

Review every unexpected 404 and rejection. Unknown labels appear as `other` or `{id}`. Reproduce gaps with synthetic inputs. Move the next device only after all expected flows pass. For rollback, point the device back to Jellyfin. Watch state does not synchronize after import.
