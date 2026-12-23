"""Print aggregate counts from a local Jellyfin snapshot, logs and media."""

import argparse
from collections import Counter
from contextlib import closing
from datetime import datetime, timedelta, timezone
from itertools import groupby
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import stat
import subprocess
import sys


# Only fixed vocabulary may become report labels, even for database types.
APPS = {
    "Swiftfin", "Infuse", "Jellyfin Media Player", "Jellyfin Web", "Findroid",
    "Streamyfin", "Jellyfin Android", "Jellyfin Android TV", "Jellyfin Roku",
    "Jellyfin iOS", "Jellyfin for Kodi", "Jellyfin for Tizen", "Jellyfin for WebOS",
    "Jellyfin Mobile", "Jellyfin Vue", "Finamp", "Roku", "Android TV", "Apple TV",
    "Android", "iPhone", "Neptune", "Channels", "TellyFlip", "Moonfin",
}
EVENTS = {
    "VideoPlayback", "VideoPlaybackStopped", "AudioPlayback", "AudioPlaybackStopped",
    "AuthenticationSucceeded", "AuthenticationFailed", "SessionStarted", "SessionEnded",
    "UserOnline", "UserOffline", "UserCreated", "UserDeleted", "UserPasswordChanged",
    "TaskCompleted", "TaskFailed", "PluginInstalled", "PluginUpdated", "PluginUninstalled",
}
IMPORTABLE = {"Movie", "Series", "Season", "Episode"}
ITEMS = IMPORTABLE | {
    "BoxSet", "Audio", "Recording", "Video", "MusicVideo", "MusicAlbum", "MusicArtist",
    "Book", "Playlist", "Folder", "CollectionFolder", "AggregateFolder", "UserRootFolder",
    "Channel", "LiveTvChannel", "LiveTvProgram", "Program", "Trailer", "Person", "Studio",
    "Genre", "MusicGenre", "Photo", "PhotoAlbum", "Year", "AudioBook",
}
US_RATINGS = {
    "APPROVED", "G", "TV-G", "TV-Y", "TV-Y7", "TV-Y7-FV", "PG", "TV-PG",
    "PG-13", "TV-14", "R", "NC-17", "TV-MA", "TV-X", "TV-AO",
}


ASCII_UPPER = str.maketrans("abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ")
DESCRIPTORS = {"L", "S", "V", "LS", "LV", "SV", "LSV"}
PG_DESCRIPTORS = DESCRIPTORS | {"D" + suffix for suffix in DESCRIPTORS | {""}}


def rating_bucket(value):
    # Mirror library::rating_score, including a single prefix and ordered descriptors.
    label = (value or "").strip().translate(ASCII_UPPER)
    for prefix in ("RATED ", "US:", "USA:"):
        if label.startswith(prefix):
            label = label[len(prefix):].strip()
            break
    if label in ("", "NR", "UNRATED", "NOT RATED", "NOT RATED YET", "N/A"):
        return "missing_or_unrated"
    if label in US_RATINGS:
        return "us_recognized"
    base, _, suffix = label.rpartition("-")
    if base in ("TV-PG", "TV-14") and suffix in PG_DESCRIPTORS:
        return "us_recognized"
    if base == "TV-MA" and suffix in DESCRIPTORS:
        return "us_recognized"
    return "unrecognized_label"


def groups(db, query, allowed, window):
    counts = Counter()
    for label, count in db.execute(query, window):
        counts[label if label in allowed else "other"] += count
    return counts


def playback_30d(db, now):
    counts = dict(total=0, vod=0, live_tv=0, missing_item=0)
    window = ((now - timedelta(days=30)).isoformat(), now.isoformat())
    for missing, kind, n in db.execute("""
            SELECT b.Id IS NULL, b.Type, count(*) FROM ActivityLogs a
            LEFT JOIN BaseItems b ON b.Id=a.ItemId
            WHERE a.Type='VideoPlayback'
              AND julianday(a.DateCreated) BETWEEN julianday(?) AND julianday(?)
            GROUP BY 1, 2""", window):
        counts["total"] += n
        kind = (kind or "").rsplit(".", 1)[-1]
        if missing:
            counts["missing_item"] += n
        elif kind in {"LiveTvChannel", "Channel", "Program", "LiveTvProgram"}:
            counts["live_tv"] += n
        elif kind in {"Movie", "Episode", "Video"}:
            counts["vod"] += n
    return counts


def stream_summary(db, fields):
    # Select only known columns. Count a file once per codec, even with multiple tracks.
    optional = ("StreamType", "Codec", "CodecTag", "PixelFormat", "BitDepth",
                "Channels", "DvProfile", "VideoRangeType")
    select = ", ".join("s." + name if name.lower() in fields else "NULL" for name in optional)
    rows = db.execute(f"""
        SELECT s.ItemId, {select} FROM MediaStreamInfos s JOIN BaseItems b ON b.Id=s.ItemId
        WHERE b.Type IN ('Movie','Episode') OR b.Type LIKE '%.Movie' OR b.Type LIKE '%.Episode'
        ORDER BY s.ItemId""")
    result = dict(files_with_streams=0)
    codecs = "codec" in fields
    if codecs:
        result.update(video_codecs=Counter(), audio_codecs=Counter(),
                      bitmap_subtitle_files=0, bitmap_only_subtitle_files=0)
        if "codectag" in fields:
            result["hevc_tags"] = Counter()
        if fields & {"pixelformat", "bitdepth"}:
            result["h264_10bit"] = 0
        if "channels" in fields:
            result["has_aac_stereo"] = 0
    if fields & {"dvprofile", "videorangetype"}:
        result["dv_profile_5"] = 0

    for _, tracks in groupby(rows, key=lambda row: row[0]):
        result["files_with_streams"] += 1
        video, audio, tags, flags = set(), set(), set(), set()
        has_text_sub = False
        has_bitmap_sub = False
        for _, kind, codec, tag, fmt, depth, channels, dv, video_range in tracks:
            codec = str(codec).lower()
            kind = str(kind).lower()
            if str(dv) == "5" or str(video_range).lower() in {"dovi5", "dovi_profile_5", "dovi profile 5"}:
                flags.add("dv_profile_5")
            if not codecs:
                continue
            # Jellyfin MediaStreamType stores Audio=0, Video=1, Subtitle=2.
            if kind in ("1", "video") or (kind == "none" and codec in VIDEO):
                video.add(codec if codec in VIDEO else "other")
                if codec == "hevc" and "hevc_tags" in result:
                    tag = str(tag or "none").lower()
                    tags.add(tag if tag in VIDEO_TAGS or tag == "none" else "other")
                if codec == "h264" and (str(depth) in ("10", "12") or re.search("10|12", str(fmt))):
                    flags.add("h264_10bit")
            elif kind in ("0", "audio") or (kind == "none" and codec in AUDIO):
                audio.add(codec if codec in AUDIO else "other")
                if codec == "aac" and str(channels) == "2":
                    flags.add("has_aac_stereo")
            elif codec in TEXT or codec in {"srt", "vtt", "tx3g"}:
                has_text_sub = True
            elif codec in BITMAP or codec in {"pgs", "pgssub", "dvdsub", "dvbsub"}:
                has_bitmap_sub = True
        if has_bitmap_sub:
            flags.add("bitmap_subtitle_files")
            if not has_text_sub:
                flags.add("bitmap_only_subtitle_files")
        if codecs:
            result["video_codecs"].update(video)
            result["audio_codecs"].update(audio)
            if tags:
                result["hevc_tags"].update(tags)
        for key in flags:
            result[key] += 1
    return result


def audit_db(path, roots, days, since, now):
    for snapshot in {path.absolute(), path.resolve()}:
        try:
            if Path(str(snapshot) + "-wal").stat().st_size:
                sys.exit("Non-empty WAL. Use a checkpointed snapshot.")
        except FileNotFoundError:
            pass
    uri = path.absolute().as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        tables = {row[0].lower() for row in db.execute(
            "SELECT name FROM sqlite_master WHERE type='table'")}

        def scalar(query, params=()):
            return db.execute(query, params).fetchone()[0]

        def columns(table):
            return {row[1].lower() for row in db.execute(f"PRAGMA table_info({table})")}

        unified = {"baseitems", "userdata"} <= tables
        if not unified and not (
            {"users", "devices", "activitylogs"} <= tables
            and {"id", "lastactivitydate"} <= columns("Users")
            and {"appname", "datelastactivity"} <= columns("Devices")
            and {"type", "datecreated"} <= columns("ActivityLogs")
        ):
            sys.exit("Unrecognized Jellyfin database snapshot.")
        window = (since.isoformat(), now.isoformat())
        recent = "BETWEEN julianday(?) AND julianday(?)"
        users = dict(total=0, active_in_window=0, with_rating_cap=0, admins=0,
                     disabled=0, live_tv_restricted=0, folder_restricted=0,
                     preference_restricted=0)
        if "users" in tables:
            users["total"] = scalar("SELECT count(*) FROM Users")
            fields = columns("Users")
            if "lastactivitydate" in fields:
                users["active_in_window"] = scalar(
                    f"SELECT count(*) FROM Users WHERE julianday(LastActivityDate) {recent}", window)
            if "maxparentalratingscore" in fields:
                users["with_rating_cap"] = scalar(
                    "SELECT count(MaxParentalRatingScore) FROM Users")
        if "permissions" in tables:
            for key, condition in {
                "admins": "Kind=0 AND Value=1",
                "disabled": "Kind=2 AND Value=1",
                "live_tv_restricted": "Kind IN (6,15) AND Value=0",
                "folder_restricted": "Kind=16 AND Value=0",
            }.items():
                users[key] = scalar(f"SELECT count(DISTINCT UserId) FROM Permissions WHERE {condition}")
            if {"id", "lastactivitydate"} <= columns("Users"):
                users["active_folder_restricted"] = scalar(f"""
                    SELECT count(DISTINCT p.UserId) FROM Permissions p JOIN Users u ON u.Id=p.UserId
                    WHERE p.Kind=16 AND p.Value=0 AND julianday(u.LastActivityDate) {recent}""", window)
        if "preferences" in tables:
            users["preference_restricted"] = scalar("""
                SELECT count(DISTINCT UserId) FROM Preferences
                WHERE Kind IN (0,10,12) AND trim(Value) NOT IN ('','false','False')""")

        devices = dict(total=0, active_in_window=0, apps_in_window={})
        if "devices" in tables:
            devices["total"] = scalar("SELECT count(*) FROM Devices")
            fields = columns("Devices")
            if "datelastactivity" in fields:
                app = "AppName" if "appname" in fields else "NULL"
                apps = groups(db, f"""SELECT {app}, count(*) FROM Devices
                    WHERE julianday(DateLastActivity) {recent} GROUP BY 1""", APPS, window)
                devices.update(active_in_window=sum(apps.values()), apps_in_window=apps)
        activity = dict(days=days, since_utc=since.isoformat(), by_type={})
        if "activitylogs" in tables:
            activity["by_type"] = groups(db, f"""SELECT Type, count(*) FROM ActivityLogs
                WHERE julianday(DateCreated) {recent} GROUP BY Type""", EVENTS, window)
        report = dict(schema="unified" if unified else "legacy_split",
                      users=users, devices=devices, activity_window=activity)
        if not unified:
            return report

        extras = dict(trickplay_items=0, media_segments=0, items_with_path=0)
        if "trickplayinfos" in tables:
            field = "DISTINCT ItemId" if "itemid" in columns("TrickplayInfos") else "*"
            extras["trickplay_items"] = scalar(f"SELECT count({field}) FROM TrickplayInfos")
        if "mediasegments" in tables:
            extras["media_segments"] = scalar("SELECT count(*) FROM MediaSegments")
        types = Counter()
        ratings = dict(us_recognized=0, unrecognized_label=0, missing_or_unrated=0)
        matches = dict(matched=0, unmatched=0)
        fields = columns("BaseItems")
        if "id" in fields:
            if "activitylogs" in tables and "itemid" in columns("ActivityLogs"):
                report["playback_30d"] = playback_30d(db, now)
            if "mediastreaminfos" in tables:
                stream_fields = columns("MediaStreamInfos")
                if "itemid" in stream_fields:
                    report["streams"] = stream_summary(db, stream_fields)
        rating = "OfficialRating" if "officialrating" in fields else "NULL"
        location = "Path" if "path" in fields else "NULL"
        for kind, label, item_path in db.execute(f"SELECT Type,{rating},{location} FROM BaseItems"):
            kind = (kind or "").rsplit(".", 1)[-1]
            types[kind if kind in ITEMS else "other"] += 1
            if kind in ("Movie", "Series"):
                ratings[rating_bucket(label)] += 1
            if item_path:
                extras["items_with_path"] += 1
                if roots and kind in IMPORTABLE:
                    hit = any(item_path == root or item_path.startswith(root.rstrip("/") + "/")
                              for root in roots)
                    matches["matched" if hit else "unmatched"] += 1
        report.update(items_by_type=types, ratings=ratings, extras=extras)
        if roots:
            total = matches["matched"] + matches["unmatched"]
            matches["ratio"] = round(matches["matched"] / total, 4) if total else None
            report["path_match"] = matches
        return report


VIDEO_TAGS = {"hvc1", "hev1", "dvh1", "dvhe"}
VIDEO = set("h264 hevc av1 vp8 vp9 mpeg1video mpeg2video mpeg4 vc1 wmv3 mjpeg prores flv1 theora".split())
AUDIO = set("aac ac3 eac3 dts truehd mp2 mp3 opus vorbis flac alac pcm_s16le pcm_s24le wmav2".split())
STREAM = re.compile(r"\s*Stream #(\d+:\d+).*?: (Video|Audio):")
MAPPING = re.compile(r"\s*Stream #(\d+:\d+).*? -> #\d+:\d+\s*\((.*)\)")
FILTER_OUTPUT = re.compile(r"\s*\S+ -> Stream #\d+:\d+\s*\((.*)\)")
LIVE = re.compile(
    r'\blive[ _]?tv\b|[?&]livestreamid=|(?:udp|rtsp|rtp)://|'
    r'"(?:IsInfiniteStream|IsLiveStream|IsLiveTv)"\s*:\s*true|'
    r'"(?:LiveStreamId|TunerHostId)"\s*:\s*"[^"]+', re.I)


def classify_log(path):
    live = bool(LIVE.search(path.name))
    inputs = {}
    modes = set()
    with path.open(encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if LIVE.search(line):
                live = True
            mapping = MAPPING.match(line)
            if mapping:
                detail = mapping[2].lower()
                if detail == "copy":
                    modes.add("copy_remux")
                    continue
                if " -> " not in detail:
                    modes.add("unknown")
                    continue
                source, target = detail.split(" -> ", 1)
                kind = inputs.get(mapping[1])
            elif filtered := FILTER_OUTPUT.match(line):
                source, target = "", filtered[1].lower()
                kind = None
            else:
                stream = STREAM.match(line)
                if stream and " -> " not in line:
                    inputs[stream[1]] = stream[2]
                continue
            codecs = {part.split()[0] for part in (source, target) if part.strip()}
            if kind == "Video" or codecs & VIDEO or target.startswith(("libx26", "libvpx")):
                modes.add("video_encode")
            elif kind == "Audio" or codecs & AUDIO:
                modes.add("audio_encode_only")
            else:
                modes.add("unknown")
    mode = next((m for m in ("video_encode", "unknown", "audio_encode_only", "copy_remux")
                 if m in modes), "unknown")
    return "live_tv" if live else "vod", mode


def walk_error(error):
    raise error


def audit_logs(root, since, now):
    def modes():
        return dict(video_encode=0, audio_encode_only=0, copy_remux=0, unknown=0)

    prefixes = dict(Transcode=0, Remux=0, DirectStream=0, other=0)
    result = dict(total_logs=0, by_prefix=prefixes, vod=modes(), live_tv=modes())
    try:
        for base, _, files in os.walk(root, followlinks=False, onerror=walk_error):
            for name in files:
                path = Path(base) / name
                if not path.match("FFmpeg.*.log"):
                    continue
                info = path.lstat()
                if not stat.S_ISREG(info.st_mode) or not since <= info.st_mtime <= now:
                    continue
                prefix = name.split(".")[1].split("-")[0]
                prefixes[prefix if prefix in prefixes else "other"] += 1
                category, mode = classify_log(path)
                result[category][mode] += 1
                result["total_logs"] += 1
    except OSError:
        sys.exit("Cannot read log directory or log file.")
    return result


PROBED = {"mp4", "m4v", "mov", "mkv", "webm"}
INDEXED = PROBED | {"avi", "ts"}
UNINDEXED = {"wmv", "mpg", "mpeg", "m2ts", "iso", "vob", "flv"}
SIDECARS = {"srt", "vtt", "ass", "ssa", "sub", "idx"}
TEXT = {"subrip", "ass", "ssa", "webvtt", "mov_text"}
BITMAP = {"hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle"}


def profile(ext, streams):
    video = None
    audio = []
    subtitles = dict(text=0, bitmap=0)
    for stream in streams:
        kind = stream.get("codec_type")
        codec = stream.get("codec_name")
        if kind == "video" and video is None:
            tag = stream.get("codec_tag_string")
            fmt = stream.get("pix_fmt", "")
            height = stream.get("height", 0)
            width = stream.get("width", 0)
            tier = "<=720p" if height <= 720 and width <= 1280 else "1080p"
            if height > 1080 or width > 1920:
                tier = "4k+"
            video = dict(codec=codec if codec in VIDEO else "other",
                         tag=tag if tag in VIDEO_TAGS else None,
                         depth="10bit" if re.search("10|12", fmt) else "8bit",
                         resolution=tier)
        elif kind == "audio":
            channels = int(stream.get("channels", 0))
            audio.append(f"{codec if codec in AUDIO else 'other'}/{channels}ch")
        elif kind == "subtitle":
            if codec in TEXT:
                subtitles["text"] += 1
            elif codec in BITMAP:
                subtitles["bitmap"] += 1
    return dict(container=ext, probed_by_corrosion=ext in PROBED,
                video=video, audio=audio, subtitles=subtitles)


def probe(path, ext):
    command = ["ffprobe", "-v", "quiet", "-protocol_whitelist", "file", "-show_entries",
               "format=format_name:stream=codec_type,codec_name,codec_tag_string,profile,"
               "pix_fmt,width,height,channels", "-of", "json", str(path.absolute())]
    try:
        data = subprocess.check_output(command, stderr=subprocess.DEVNULL, timeout=60,
                                       env={"PATH": os.environ.get("PATH", os.defpath)})
        streams = json.loads(data)["streams"]
        return profile(ext, streams) if streams else None
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
        return None


def media_files(root, result):
    def skip(path):
        if path.name.startswith("."):
            return True
        if path.is_symlink():
            result["symlinks_skipped"] += 1
            return True
        return False

    if root.is_symlink():
        result["symlinks_skipped"] += 1
        return
    for base, dirs, files in os.walk(root, followlinks=False, onerror=walk_error):
        folder = Path(base)
        dirs[:] = [d for d in dirs if not skip(folder / d)]
        for name in files:
            path = folder / name
            if skip(path):
                continue
            ext = path.suffix[1:].lower()
            if ext in UNINDEXED:
                result["unindexed_video_extensions"][ext] += 1
            elif ext in SIDECARS:
                result["sidecar_subtitles"][ext] += 1
            elif ext in INDEXED and path.is_file():
                result["indexed_files"] += 1
                result["unprobed_containers"] += ext not in PROBED
                yield path


def summarize(summary, entry):
    summary["containers"][entry["container"]] += 1
    video = entry["video"]
    if video:
        summary["video_codecs"][video["codec"]] += 1
        summary["video_tags"][video["tag"] or "none"] += 1
        summary["video_depth"][video["depth"]] += 1
        summary["resolutions"][video["resolution"]] += 1
        summary["h264_10bit"] += video["codec"] == "h264" and video["depth"] == "10bit"
    summary["audio_codecs"].update({track.split("/")[0] for track in entry["audio"]})
    summary["has_aac_stereo"] += "aac/2ch" in entry["audio"]
    subs = entry["subtitles"]
    embedded = summary["embedded_subtitles"]
    embedded["text_files"] += subs["text"] > 0
    embedded["bitmap_files"] += subs["bitmap"] > 0
    embedded["bitmap_only_files"] += subs["bitmap"] > 0 and not subs["text"]


def audit_media(roots, limit, verbose):
    if not shutil.which("ffprobe"):
        sys.exit("Media audit requires ffprobe.")
    summary = dict(containers=Counter(), video_codecs=Counter(), video_tags=Counter(),
                   video_depth=Counter(), resolutions=Counter(), audio_codecs=Counter(),
                   has_aac_stereo=0, h264_10bit=0,
                   embedded_subtitles=dict(text_files=0, bitmap_files=0, bitmap_only_files=0))
    result = dict(symlinks_skipped=0, unindexed_video_extensions=Counter(),
                  sidecar_subtitles=Counter(), probe_failed=0, indexed_files=0,
                  probed_files=0, unprobed_containers=0, summary=summary)
    profiles = Counter()
    for root in roots:
        paths = sorted(media_files(root, result))
        count = min(limit, len(paths)) if limit else len(paths)
        for i in range(count):
            # Midpoint of each equal slice, including when only one probe is requested.
            path = paths[(2 * i + 1) * len(paths) // (2 * count)]
            result["probed_files"] += 1
            entry = probe(path, path.suffix[1:].lower())
            if entry is None:
                result["probe_failed"] += 1
                continue
            summarize(summary, entry)
            if verbose:
                profiles[json.dumps(entry)] += 1
    if verbose:
        result["profiles"] = [dict(count=n, **json.loads(key)) for key, n in profiles.most_common()]
    return result


def signals(report):
    db = report.get("db", {})
    users = db.get("users", {})
    ratings = db.get("ratings", {})
    items = db.get("items_by_type", {})
    streams = db.get("streams", {})
    media = report.get("media", {})
    summary = media.get("summary", {})
    # Prefer full-library metrics where available. Never add sampled counts to them.
    video = streams.get("video_codecs", summary.get("video_codecs", {}))
    tags = streams.get("hevc_tags", summary.get("video_tags", {}))
    subs = summary.get("embedded_subtitles", {})
    logs = report.get("logs", {})
    vod, live = logs.get("vod", {}), logs.get("live_tv", {})
    admins = users.get("admins", 0)
    flags = {
        "legacy_db_schema": db.get("schema") == "legacy_split",
        "no_logs_in_window": logs.get("total_logs") == 0,
        "multiple_admins": admins if admins > 1 else 0,
        "disabled_users": users.get("disabled"),
        "live_tv_restricted_users": users.get("live_tv_restricted"),
        "folder_restricted_users": users.get("folder_restricted"),
        "active_folder_restricted_users": users.get("active_folder_restricted"),
        "preference_restricted_users": users.get("preference_restricted"),
        "non_us_ratings_with_capped_users": users.get("with_rating_cap") and ratings.get("unrecognized_label"),
        "unrated_with_capped_users": users.get("with_rating_cap") and ratings.get("missing_or_unrated"),
        "path_mismatch_unmatched": db.get("path_match", {}).get("unmatched"),
        "boxsets": items.get("BoxSet"),
        "audio_items": items.get("Audio"),
        "dvr_recordings": items.get("Recording"),
        "unprobed_containers": media.get("unprobed_containers"),
        "symlinks_skipped": media.get("symlinks_skipped"),
        "unindexed_video": sum(media.get("unindexed_video_extensions", {}).values()),
        "non_vtt_srt_sidecars": sum(n for ext, n in media.get("sidecar_subtitles", {}).items()
                                    if ext not in ("srt", "vtt")),
        "probe_failures": media.get("probe_failed"),
        "bitmap_only_subtitles": streams.get("bitmap_only_subtitle_files") or subs.get("bitmap_only_files"),
        "hev1_tags": tags.get("hev1") or summary.get("video_tags", {}).get("hev1"),
        "h264_10bit": streams.get("h264_10bit", summary.get("h264_10bit")),
        "av1_or_vc1": video.get("av1", 0) + video.get("vc1", 0),
        "vod_video_transcodes": vod.get("video_encode"),
        "vod_audio_only_transcodes": vod.get("audio_encode_only"),
        "live_tv_transcodes": live.get("video_encode", 0) + live.get("audio_encode_only", 0),
        "unknown_logs": vod.get("unknown", 0) + live.get("unknown", 0),
    }
    return {key: value for key, value in flags.items() if value}


class Parser(argparse.ArgumentParser):
    def error(self, message):
        # argparse normally echoes invalid arguments.
        self.exit(2, "Invalid audit arguments. See --help.\n")


def main():
    parser = Parser(prog="audit.py", description=__doc__, allow_abbrev=False)
    parser.add_argument("--db", type=Path, metavar="PATH")
    parser.add_argument("--expect-root", action="append", metavar="PATH")
    parser.add_argument("--logs", type=Path, metavar="PATH")
    parser.add_argument("--days", type=int, default=30, help="UTC lookback (default 30)")
    parser.add_argument("--media", type=Path, action="append", metavar="PATH")
    parser.add_argument("--max-files", type=int, default=25, metavar="N",
                        help="probe N indexed files per root (default 25, 0 for all)")
    parser.add_argument("--verbose", action="store_true", help="include detailed media profiles")
    args = parser.parse_args()
    if args.days < 1 or args.max_files < 0:
        parser.error("positive integers required")
    now = datetime.now(timezone.utc)
    since = now - timedelta(days=args.days)
    report = {}
    if args.db:
        report["db"] = audit_db(args.db, args.expect_root, args.days, since, now)
    if args.logs:
        report["logs"] = audit_logs(args.logs, since.timestamp(), now.timestamp())
    if args.media:
        report["media"] = audit_media(args.media, args.max_files, args.verbose)
    report["signals"] = signals(report)
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # Input errors and subprocess exceptions can contain private paths or values.
        sys.exit("Audit failed. Check input format and read permissions.")
