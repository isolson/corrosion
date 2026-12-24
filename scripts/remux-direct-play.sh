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
  dir=$(CDPATH="" cd -P -- "$(dirname -- "$in")" && pwd -P) || return 1
  base=$(basename -- "$in"); stem="${base%.*}"; ext="${base##*.}"
  in="${dir%/}/$base"
  out="${dir%/}/$stem.mp4"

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
  local audio a channels default comment main="" i=0 has_stereo=0 convert=0
  audio=$(probe "$in" a codec_name,channels:stream_disposition=default,comment) || return 1
  while IFS=, read -r a channels default comment; do
    [ -n "$a" ] || continue
    # Prefer the default film track when downmixing, even if commentary comes first.
    if [ "$comment" = 0 ]; then
      if [ -z "$main" ] || [ "$default" = 1 ]; then main=$i; fi
      if [ "$a" = aac ] && [ "$channels" = 2 ]; then has_stereo=1; fi
    fi
    args+=(-map "0:a:$i")
    case "$a" in
      aac|ac3|eac3) args+=("-c:a:$i" copy) ;;
      dts|truehd|flac|pcm*|mlp|opus|vorbis) convert=1; args+=("-c:a:$i" eac3 "-b:a:$i" 640k) ;;
      *) log "SKIP $in: audio codec $a has no MP4 mapping"; return 0 ;;
    esac
    i=$((i + 1))
  done <<<"$audio"
  if [ "$i" -eq 0 ]; then log "SKIP $in: no audio stream"; return 0; fi
  if [ -z "$main" ]; then log "SKIP $in: no non-commentary audio stream"; return 0; fi
  if [ "$has_stereo" -eq 0 ]; then args+=(-map "0:a:$main" "-c:a:$i" aac "-ac:a:$i" 2 "-b:a:$i" 192k); fi

  # Compliant already: MP4, H.264 or hvc1 HEVC, stereo AAC film audio, no audio to convert.
  if [ "$ext" = mp4 ] && [ "$has_stereo" -eq 1 ] && [ "$convert" -eq 0 ] \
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

  # Reserve a hidden file beside the destination. Its random suffix needs an explicit muxer.
  tmp=$(mktemp "$dir/.remux.XXXXXXXXXX") || { log "FAIL $in: cannot create temporary file"; return 1; }
  if ! ffmpeg -nostdin -v error -y -i "$in" "${args[@]}" -f mp4 "$tmp"; then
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

  # mktemp starts at 0600. Give the verified MP4 normal file permissions under the caller's umask.
  if ! chmod '=rw' "$tmp"; then
    rm -f -- "$tmp"; log "FAIL $in: cannot set output permissions. Original untouched."; return 1
  fi

  # Archive under the original's absolute path so equal basenames never collide. Fail closed.
  local arch="$ARCHIVE_DIR/${dir#/}/$base"
  if [ -e "$arch" ]; then rm -f -- "$tmp"; log "FAIL $in: $arch exists. Original untouched."; return 1; fi
  mkdir -p -- "$(dirname -- "$arch")"
  if ! mv -- "$in" "$arch"; then rm -f -- "$tmp"; log "FAIL $in: archive move failed. Original untouched."; return 1; fi
  if [ -e "$in" ] || [ -e "$out" ]; then
    log "FAIL $in: target still occupied. Output left at $tmp, original at $arch."; return 1
  fi
  if ! mv -- "$tmp" "$out"; then
    log "FAIL $in: cannot publish $out. Output left at $tmp, original at $arch."; return 1
  fi
  log "DONE $out"
}

if [ "$#" -eq 0 ]; then log "usage: APPLY=1 $0 FILE..."; exit 64; fi
if ! command -v ffmpeg >/dev/null || ! command -v ffprobe >/dev/null; then log "ffmpeg and ffprobe required"; exit 69; fi
[ "$APPLY" = 1 ] || log "DRY RUN. Set APPLY=1 to write files."
status=0
for f in "$@"; do remux_one "$f" || status=1; done
exit "$status"
