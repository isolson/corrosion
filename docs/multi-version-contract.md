# Multi-version pre-transcoded fallback contract

Corrosion serves pre-transcoded fallback copies without runtime VOD transcoding or VOD HLS.
This contract is backwards-compatible with standard Jellyfin clients and shared by Corrosion's Web UI and native clients.

## 1. On-disk layout

Configure one or more read-only fallback directories in `server.json`:

```json
{
  "movies": ["/media/Movies"],
  "shows": ["/media/Shows"],
  "fallbacks": ["/media/fallbacks"]
}
```

Fallback files mirror the primary library's relative path under a fallback root, either directly or prefixed by the library root directory name:

- `/media/Movies/Title (2020)/Title (2020).mkv`
- `/media/fallbacks/Movies/Title (2020)/Title (2020).mp4` (auto-labeled from video resolution and codec, e.g. `720p H.264`)
- `/media/fallbacks/Movies/Title (2020)/Title (2020) - 720p.mp4` (labeled `720p`)

Rules:
- Match the full file stem first. For example, `Film - Extended.mp4` belongs to `Film - Extended.mkv` when both that title and `Film.mkv` exist. Only try removing a final ` - label` if no exact match exists. Skip matches with multiple owners.
- Primary item IDs never change, so existing watch state, favorites and imports stay intact.
- Symlinks under fallback roots are ignored during scan and rejected on read via per-component `O_NOFOLLOW` `openat`.
- Dotfiles (such as in-progress `.fallback.*.mp4` files) are ignored during scan.

## 2. Jellyfin API contract

### Item `MediaSources`
- One logical `Item` returns all versions in `MediaSources`, ordered highest bitrate first (primary preferred on ties).
- `MediaSourceCount` is included when an item has more than one source.
- Each fallback source gets:
  - A stable 32-character hex `Id` derived from its canonical path.
  - Accurate `Container`, `Size`, `Bitrate`, `RunTimeTicks`, `MediaStreams`, `SupportsDirectPlay: true`, `SupportsDirectStream: true`, `SupportsTranscoding: false`.
  - Inherited external `.srt`/`.vtt` subtitles from the primary item, with `DeliveryUrl: "/Videos/{item_id}/{source_id}/Subtitles/{orig_idx}/Stream.vtt"`.
  - `DirectStreamUrl: "/Videos/{item_id}/stream?Static=true&MediaSourceId={source_id}"`.

### `POST|GET /Items/{id}/PlaybackInfo`
- Without `MediaSourceId`: evaluates every `MediaSource` against `DeviceProfile.DirectPlayProfiles`, `DeviceProfile.CodecProfiles` (`Width`, `Height`, `VideoBitrate`, `AudioChannels`), `MaxWidth`, `MaxHeight`, `MaxStreamingBitrate`, `MaxAudioChannels`, and any per-device compatibility override. Returns all compatible sources sorted highest bitrate first.
- With `MediaSourceId`: negotiates strictly against that source.
- If zero sources fit: returns `{"ErrorCode":"NoCompatibleStream","MediaSources":[]}` with header `x-incompatible: 1`.

### Streaming and watch state
- `GET|HEAD /Videos/{item_id}/stream?Static=true&MediaSourceId={source_id}` streams the selected variant with byte ranges (`206`) and `api_key` query auth.
- Legacy Jellyfin clients that pass `MediaSource.Id` in the path (`GET|HEAD /Videos/{source_id}/stream`, `original`, or `/Videos/{source_id}/.../Subtitles/{idx}/...`) are resolved to the owning item and variant.
- Every stream and subtitle route enforces the parent item's parental rating cap (`404` when blocked).
- `POST /Sessions/Playing*` always persists watch state and resume position on the parent `Item.Id`, even if a client sends `ItemId = source_id`.

## 3. Per-device compatibility overrides

Some third-party clients misreport hardware decoder capabilities. An administrator (or device owner) can override a device's compatibility policy via browser session:

- `POST /account/devices/{id}` with `{"h264_only": true|false, "max_bitrate": <bps>|null}`.
- `h264_only: true` restricts `PlaybackInfo` to MP4/M4V containers with H.264 video and AAC audio (or silent video).
- `max_bitrate` caps eligible `MediaSources` server-side.
- Updating an app password entry updates all its active linked sessions and applies to future logins from that password.
- Stored in `state.json` under each device with `#[serde(default)]` for lossless upgrades.

## 4. First-party client behavior (Web, Apple, Android TV)

1. Retain the full `MediaSources` array from `PlaybackInfo` rather than discarding sources after index `0`.
2. Show a quality selector (`Auto` plus each compatible source) when `MediaSources.length > 1`.
3. On decode error, audio-only playback (video track unsupported or zero decoded video frames), or video-only playback (audio track unsupported), automatically switch to the next lower compatible `MediaSource` at the same timestamp before showing a playback error.
4. In `Auto` mode, downgrade on sustained stalling and upgrade conservatively only after sustained stall-free playback with buffer/bandwidth headroom and hysteresis.
5. The web player keeps a paused title paused and clears the loading indicator when the replacement source is ready. If no compatible source remains after a decode failure, it stops playback and progress reports before showing the error.
