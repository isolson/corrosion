"""Offline audit CLI checks using only synthetic inputs."""

from contextlib import closing
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest

import audit


SCRIPT = Path(__file__).with_name("audit.py")
FIXTURES = SCRIPT.parent.parent / "tests" / "fixtures"
CANARIES = ("PrivateDir", "PrivateFile", "PrivateUser", "PrivateDevice", "PrivateApp",
            "PrivateURL", "PrivatePath", "PrivateType", "PrivateToken", "PrivateID")


class AuditTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "PrivateDir #?%"
        self.root.mkdir()
        self.db = self.root / "PrivateFile.db"

    def cli(self, *args, fail=False, env=None):
        p = subprocess.run([sys.executable, SCRIPT, *args], text=True, capture_output=True, env=env)
        for canary in CANARIES:
            self.assertNotIn(canary, p.stdout + p.stderr)
        if fail:
            self.assertNotEqual(p.returncode, 0)
            self.assertEqual(p.stdout, "")
            self.assertTrue(p.stderr)
            self.assertNotIn("Traceback", p.stderr)
            return p.stderr
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(p.stderr, "")
        return json.loads(p.stdout)

    def snapshot(self, unified=True):
        now = datetime.now(timezone.utc)
        recent = (now - timedelta(days=5)).isoformat()
        old = (now - timedelta(days=31)).isoformat()
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript(f"""
                PRAGMA journal_mode=WAL;
                CREATE TABLE Users(Id, Username, LastActivityDate, MaxParentalRatingScore);
                INSERT INTO Users VALUES ('PrivateID','PrivateUser','{recent}',0),
                                         ('b','name','{old}',NULL);
                CREATE TABLE Devices(DeviceName, AppName, DateLastActivity);
                INSERT INTO Devices VALUES ('PrivateDevice','Swiftfin','{recent}'),
                    ('PrivateDevice','PrivateApp','{recent}'),('old','Infuse','{old}');
                CREATE TABLE ActivityLogs(Type, DateCreated);
                INSERT INTO ActivityLogs VALUES ('VideoPlayback','{recent}'),
                    ('VideoPlaybackStopped','{recent}'),('AuthenticationSucceeded','{recent}'),
                    ('PrivateType','{recent}'),('VideoPlayback','{old}');
            """)
            if unified:
                db.executescript("""
                    CREATE TABLE Permissions(UserId,Kind,Value);
                    INSERT INTO Permissions VALUES ('PrivateID',0,1),('b',0,1),('b',2,1),
                        ('b',6,0),('b',15,0),('b',16,1),('PrivateID',16,0);
                    CREATE TABLE Preferences(UserId,Kind,Value);
                    INSERT INTO Preferences VALUES ('PrivateID',0,'False'),('PrivateID',12,' '),
                        ('b',10,'true'),('b',12,'PrivateToken');
                    CREATE TABLE BaseItems(Type, OfficialRating, Path);
                    INSERT INTO BaseItems VALUES
                        ('MediaBrowser.Movie','Rated PG-13','/PrivatePath/a'),
                        ('MediaBrowser.Series','USA: tv-14-dlsv','/second/b'),
                        ('Movie','DE:12','/PrivatePath2/c'),('Movie',NULL,'/other/d'),
                        ('Series','Unrated','/second/e'),('BoxSet',NULL,NULL),
                        ('Season',NULL,'/second/f'),('Episode',NULL,'/second/g'),
                        ('PrivateType',NULL,'/PrivatePath/h');
                    CREATE TABLE UserData(ItemId);
                    CREATE TABLE TrickplayInfos(ItemId);
                    INSERT INTO TrickplayInfos VALUES ('PrivateID'),('PrivateID');
                    CREATE TABLE MediaSegments(ItemId);
                    INSERT INTO MediaSegments VALUES ('PrivateID'),('PrivateID');
                """)

    def test_unified(self):
        self.snapshot()
        result = self.cli("--db", self.db, "--expect-root", "/PrivatePath",
                          "--expect-root", "/second/")
        db = result["db"]
        self.assertEqual(db["schema"], "unified")
        self.assertEqual(db["users"], dict(total=2, active_in_window=1, with_rating_cap=1,
                         admins=2, disabled=1, live_tv_restricted=1, folder_restricted=1,
                         active_folder_restricted=1, preference_restricted=1))
        self.assertEqual(db["devices"], dict(total=3, active_in_window=2,
                                             apps_in_window={"Swiftfin": 1, "other": 1}))
        window = db["activity_window"]
        self.assertEqual(window["days"], 30)
        self.assertEqual(datetime.fromisoformat(window["since_utc"]).tzinfo, timezone.utc)
        self.assertEqual(window["by_type"], dict(VideoPlayback=1, VideoPlaybackStopped=1,
                                                AuthenticationSucceeded=1, other=1))
        self.assertEqual(db["items_by_type"], dict(Movie=3, Series=2, Season=1,
                                                  Episode=1, BoxSet=1, other=1))
        self.assertEqual(db["ratings"], dict(us_recognized=2, unrecognized_label=1,
                                             missing_or_unrated=2))
        self.assertEqual(db["extras"], dict(trickplay_items=1, media_segments=2, items_with_path=8))
        self.assertEqual(db["path_match"], dict(matched=5, unmatched=2, ratio=0.7143))
        self.assertNotIn("playback_30d", db)
        self.assertNotIn("streams", db)
        self.assertEqual(result["signals"], dict(
            multiple_admins=2, disabled_users=1, live_tv_restricted_users=1,
            folder_restricted_users=1, active_folder_restricted_users=1,
            preference_restricted_users=1, non_us_ratings_with_capped_users=1,
            unrated_with_capped_users=2, path_mismatch_unmatched=2, boxsets=1))
        short = self.cli("--db", self.db, "--days", "2")["db"]
        self.assertNotIn("path_match", short)
        self.assertEqual(short["activity_window"]["by_type"], {})
        self.assertEqual(short["devices"]["active_in_window"], 0)

    def test_playback_and_streams(self):
        self.snapshot()
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                ALTER TABLE BaseItems ADD COLUMN Id;
                UPDATE BaseItems SET Id=rowid;
                INSERT INTO BaseItems(Type,Id) VALUES ('MediaBrowser.LiveTvChannel',20),
                    ('Program',21),('Audio',22),('Recording',23);
                ALTER TABLE ActivityLogs ADD COLUMN ItemId;
                UPDATE ActivityLogs SET ItemId=1;
                INSERT INTO ActivityLogs VALUES
                    ('VideoPlayback',datetime('now','-4 days'),20),
                    ('VideoPlayback',datetime('now','-4 days'),21),
                    ('VideoPlayback',datetime('now','-4 days'),'PrivateID'),
                    ('VideoPlayback',datetime('now','-4 days'),8);
                CREATE TABLE MediaStreamInfos(ItemId,StreamType,Codec,CodecTag,PixelFormat,
                                              Channels,DvProfile);
                INSERT INTO MediaStreamInfos VALUES
                    (1,1,'h264','PrivateType','yuv420p10le',NULL,NULL),
                    (1,0,'aac',NULL,NULL,2,NULL),(1,0,'aac',NULL,NULL,6,NULL),
                    (1,2,'pgs',NULL,NULL,NULL,NULL),(1,2,'dvd_subtitle',NULL,NULL,NULL,NULL),
                    (2,1,'vc1',NULL,NULL,NULL,NULL),
                    (3,'Video','HEVC','hev1',NULL,NULL,5),
                    (3,2,'pgs',NULL,NULL,NULL,NULL),(3,2,'subrip',NULL,NULL,NULL,NULL),
                    (4,'Video','hevc','PrivateType',NULL,NULL,NULL),
                    (8,'Video','av1',NULL,NULL,NULL,NULL),
                    (8,'Audio','PrivateToken',NULL,NULL,6,NULL);
            """)
        result = self.cli("--db", self.db, "--days", "2")
        db = result["db"]
        self.assertEqual(db["playback_30d"], dict(total=5, vod=2, live_tv=2, missing_item=1))
        self.assertEqual(db["activity_window"]["by_type"], {})
        self.assertEqual(db["streams"], dict(
            files_with_streams=4, video_codecs=dict(h264=1, hevc=2, av1=1),
            audio_codecs=dict(aac=1, other=1), h264_10bit=1, has_aac_stereo=1,
            hevc_tags=dict(hev1=1, other=1), dv_profile_5=1,
            bitmap_subtitle_files=2, bitmap_only_subtitle_files=1))
        for key in ("audio_items", "dvr_recordings", "hev1_tags", "av1_or_vc1",
                    "h264_10bit", "bitmap_only_subtitles"):
            self.assertEqual(result["signals"][key], 1)

    def test_partial_stream_schema(self):
        self.snapshot()
        def update(sql):
            with closing(sqlite3.connect(self.db)) as db:
                db.executescript(sql)
            return self.cli("--db", self.db)["db"]

        report = update("""
            ALTER TABLE BaseItems ADD COLUMN Id;
            UPDATE BaseItems SET Id=rowid;
            CREATE TABLE MediaStreamInfos(ItemId,Codec);
            INSERT INTO MediaStreamInfos VALUES (1,'h264'),(1,'ac3');
        """)
        self.assertEqual(report["streams"], dict(files_with_streams=1, video_codecs={"h264": 1},
                                                audio_codecs={"ac3": 1}, bitmap_subtitle_files=0,
                                                bitmap_only_subtitle_files=0))
        report = update("""
            ALTER TABLE MediaStreamInfos ADD COLUMN BitDepth DEFAULT 10;
            ALTER TABLE MediaStreamInfos ADD COLUMN VideoRangeType DEFAULT 'DOVI';
        """)
        self.assertEqual(report["streams"]["h264_10bit"], 1)
        self.assertEqual(report["streams"]["dv_profile_5"], 0)
        report = update("DROP TABLE MediaStreamInfos; CREATE TABLE MediaStreamInfos(Id);")
        self.assertNotIn("streams", report)

    def test_ratings(self):
        for label in ("US: TV-MA-LSV", "APPROVED", "tv-y7-fv", "TV-PG-D", "TV-14-DV", "TV-X"):
            self.assertEqual(audit.rating_bucket(label), "us_recognized")
        for label in ("TV-MA-D", "TV-14-VD", "TV-PG-", "USA: Rated R", "FSK 12"):
            self.assertEqual(audit.rating_bucket(label), "unrecognized_label")

    def test_legacy(self):
        self.snapshot(False)
        result = self.cli("--db", self.db)
        self.assertEqual(result["signals"], {"legacy_db_schema": True})
        db = result["db"]
        self.assertEqual(db["schema"], "legacy_split")
        self.assertNotIn("ratings", db)
        self.assertEqual(db["users"]["active_in_window"], 1)
        self.assertEqual(db["users"]["admins"], 0)
        self.assertEqual(db["devices"]["total"], 3)
        self.assertEqual(db["activity_window"]["by_type"]["VideoPlayback"], 1)

    def test_unrecognized_snapshots(self):
        self.db.touch()
        self.assertIn("Jellyfin", self.cli("--db", self.db, fail=True))
        with closing(sqlite3.connect(self.db)) as db:
            db.executescript("""
                CREATE TABLE Users(Id, PrivateUser);
                CREATE TABLE Devices(Id);
                CREATE TABLE ActivityLogs(PrivateToken);
            """)
        self.assertIn("Jellyfin", self.cli("--db", self.db, fail=True))

    def test_snapshot_read_only_and_wal_refusal(self):
        self.snapshot()
        self.root.chmod(0o555)
        try:
            self.assertEqual(self.cli("--db", self.db)["db"]["schema"], "unified")
            self.assertEqual(list(self.root.iterdir()), [self.db])
        finally:
            self.root.chmod(0o755)
        Path(str(self.db) + "-wal").write_bytes(b"PrivateToken")
        self.assertIn("WAL", self.cli("--db", self.db, fail=True))

    def log(self, name, mapping):
        path = self.root / f"FFmpeg.{name}.PrivateFile.log"
        path.write_text("https://PrivateURL/PrivatePath?token=PrivateToken\n" + mapping)
        return path

    def test_logs(self):
        video = "  Stream #0:0 -> #0:0 (hevc (native) -> h264 (libx264))\n"
        audio = "  Stream #0:1 -> #0:1 (ac3 (native) -> aac (native))\n"
        copy = "  Stream #0:0 -> #0:0 (copy)\n"
        self.log("Transcode.1", video + audio)
        self.log("Transcode.2", copy + audio)
        self.log("Remux", copy)
        self.log("LiveTv", video)
        self.log("DirectStream", "/LiveTV/PrivatePath\n" + copy)
        self.log("PrivateType", "no mapping")
        old = self.log("Transcode.old", video)
        os.utime(old, (time.time(), time.time() - 31 * 86400))
        report = self.cli("--logs", self.root)
        logs = report["logs"]
        self.assertEqual(logs["total_logs"], 6)
        self.assertEqual(logs["by_prefix"], dict(Transcode=2, Remux=1, DirectStream=1, other=2))
        self.assertEqual(logs["vod"], dict(video_encode=1, audio_encode_only=1, copy_remux=1, unknown=1))
        self.assertEqual(logs["live_tv"], dict(video_encode=1, audio_encode_only=0, copy_remux=1, unknown=0))
        self.assertEqual(report["signals"], dict(vod_video_transcodes=1,
                         vod_audio_only_transcodes=1, live_tv_transcodes=1, unknown_logs=1))

    def test_filtered_video_with_copied_audio(self):
        mapping = ("  Stream #0:0 (h264) -> scale:default\n"
                   "  scale:default -> Stream #0:0 ({})\n"
                   "  Stream #0:1 -> #0:1 (copy)\n")
        self.log("Transcode.1", mapping.format("mpeg4"))
        self.log("Transcode.2", mapping.format("PrivateType"))
        report = self.cli("--logs", self.root)
        self.assertEqual(report["logs"]["vod"], dict(
            video_encode=1, audio_encode_only=0, copy_remux=0, unknown=1))
        self.assertEqual(report["signals"], dict(vod_video_transcodes=1, unknown_logs=1))

    def test_empty_logs(self):
        report = self.cli("--logs", self.root)
        self.assertEqual(report["logs"]["total_logs"], 0)
        self.assertIs(report["signals"]["no_logs_in_window"], True)

    def test_unreadable_logs(self):
        log = self.log("PrivateType", "PrivateToken")
        nested = self.root / "PrivatePath"
        nested.mkdir()
        for path in (self.root, nested, log):
            mode = path.stat().st_mode
            path.chmod(0)
            try:
                if os.access(path, os.R_OK):
                    self.skipTest("privileged account bypasses permission bits")
                self.assertIn("Cannot read log", self.cli("--logs", self.root, fail=True))
            finally:
                path.chmod(mode)

    def test_profile(self):
        p = audit.profile("mp4", [
            dict(codec_type="video", codec_name="hevc", codec_tag_string="dvh1",
                 pix_fmt="yuv420p12le", width=3840, height=2160),
            dict(codec_type="audio", codec_name="eac3", channels=6),
            dict(codec_type="subtitle", codec_name="ass"),
            dict(codec_type="subtitle", codec_name="dvd_subtitle"),
        ])
        self.assertEqual(p["video"], dict(codec="hevc", tag="dvh1", depth="10bit", resolution="4k+"))
        self.assertEqual(p["audio"], ["eac3/6ch"])
        self.assertEqual(p["subtitles"], dict(text=1, bitmap=1))

    def test_media_without_external_tools(self):
        # Exercise grouping and redaction even on hosts without ffprobe.
        tool = self.root / "ffprobe"
        tool.write_text("""#!/bin/sh
echo PrivatePath >&2
echo '{"streams":[{"codec_type":"video","codec_name":"PrivateType","codec_tag_string":"PrivateID"}]}'
""")
        tool.chmod(0o700)
        for n in range(2):
            shutil.copyfile(FIXTURES / "blue.ts", self.root / f"PrivateFile{n}.ts")
        (self.root / "PrivateFile.srt").touch()
        (self.root / "PrivateFile.wmv").touch()
        (self.root / "link").symlink_to(FIXTURES)
        media = self.cli("--media", self.root, "--verbose", env={"PATH": str(self.root)})["media"]
        self.assertEqual(media["symlinks_skipped"], 1)
        self.assertEqual(media["sidecar_subtitles"], {"srt": 1})
        self.assertEqual(media["unindexed_video_extensions"], {"wmv": 1})
        self.assertEqual(media["profiles"][0]["count"], 2)
        self.assertEqual(media["profiles"][0]["video"]["codec"], "other")

    @unittest.skipUnless(shutil.which("ffprobe"), "ffprobe unavailable")
    def test_media_and_combined_redaction(self):
        self.snapshot()
        self.log("Transcode", "PrivateToken")
        for name in ("h264-aac.mp4", "blue.ts"):
            shutil.copyfile(FIXTURES / name, self.root / ("PrivateFile" + name))
        for ext in ("wmv", "srt", "ASS", "mkv"):
            (self.root / ("PrivateFile." + ext)).touch()
        (self.root / ".hidden").mkdir()
        (self.root / ".hidden" / "movie.mp4").touch()
        (self.root / ".hidden.mp4").touch()
        (self.root / "link.mp4").symlink_to(FIXTURES / "h264-aac.mp4")
        (self.root / "link").symlink_to(FIXTURES)
        result = self.cli("--db", self.db, "--logs", self.root,
                          "--media", self.root, "--media", self.root / "link", "--verbose")
        media = result["media"]
        self.assertEqual(media["symlinks_skipped"], 3)
        self.assertEqual(media["sidecar_subtitles"], {"srt": 1, "ass": 1})
        self.assertEqual(media["unindexed_video_extensions"], {"wmv": 1})
        self.assertEqual(media["indexed_files"], 3)
        self.assertEqual(media["probe_failed"], 1)
        profiles = {p["container"]: p for p in media["profiles"]}
        self.assertFalse(profiles["ts"]["probed_by_corrosion"])
        self.assertTrue(profiles["mp4"]["probed_by_corrosion"])
        self.assertEqual(profiles["mp4"]["audio"], ["aac/2ch"])
        self.assertEqual(profiles["mp4"]["video"]["codec"], "h264")
        self.assertEqual(result["signals"]["unprobed_containers"], 1)
        self.assertEqual(result["signals"]["probe_failures"], 1)
        self.assertEqual(media["probed_files"], 3)
        self.assertEqual(media["summary"]["has_aac_stereo"], 1)

    def test_full_walk_and_per_root_sampling(self):
        tool = self.root / "ffprobe"
        tool.write_text("""#!/bin/sh
for path do :; done
case "$path" in
  */middle.mp4) codec=h264 ;;
  */middle.mkv) codec=hevc ;;
  *) exit 1 ;;
esac
echo '{"streams":[{"codec_type":"video","codec_name":"'"$codec"'","pix_fmt":"yuv420p10le"},
{"codec_type":"audio","codec_name":"aac","channels":2},
{"codec_type":"subtitle","codec_name":"dvd_subtitle"}]}'
""")
        tool.chmod(0o700)
        movies, shows = self.root / "PrivateFile", self.root / "PrivatePath"
        for folder, middle, extra in [(movies, "middle.mp4", "z.iso"), (shows, "middle.mkv", "z.mpg")]:
            folder.mkdir()
            for name in ("a.ts", middle, "z.avi", extra, "z.srt", "z.vtt"):
                (folder / name).touch()
            (folder / "z.link").symlink_to(FIXTURES)
        env = {"PATH": str(self.root)}
        args = ("--media", movies, "--media", shows)
        report = self.cli(*args, "--max-files", "1", env=env)
        media = report["media"]
        self.assertNotIn("profiles", media)
        self.assertEqual(media["indexed_files"], 6)
        self.assertEqual(media["probed_files"], 2)
        self.assertEqual(media["unindexed_video_extensions"], dict(iso=1, mpg=1))
        self.assertEqual(media["sidecar_subtitles"], dict(srt=2, vtt=2))
        self.assertEqual(media["summary"], dict(
            containers=dict(mp4=1, mkv=1), video_codecs=dict(h264=1, hevc=1),
            video_tags=dict(none=2), video_depth={"10bit": 2}, resolutions={"<=720p": 2},
            audio_codecs=dict(aac=2), has_aac_stereo=2, h264_10bit=1,
            embedded_subtitles=dict(text_files=0, bitmap_files=2, bitmap_only_files=2)))
        self.assertEqual(report["signals"], dict(unindexed_video=2, unprobed_containers=4,
                         symlinks_skipped=2, h264_10bit=1, bitmap_only_subtitles=2))
        (movies / "z.ass").touch()
        (shows / "z.sub").touch()
        all_files = self.cli(*args, "--max-files", "0", env=env)
        self.assertEqual(all_files["media"]["probed_files"], 6)
        self.assertEqual(all_files["signals"]["non_vtt_srt_sidecars"], 2)
        for i in range(25):
            (movies / f"{i}.mp4").touch()
        default = self.cli(*args, env=env)["media"]
        self.assertEqual(default["indexed_files"], 31)
        self.assertEqual(default["probed_files"], 28)

    def test_redacted_errors(self):
        self.cli("--max-files", "-1", fail=True)
        self.cli("--days", "PrivateToken", fail=True)
        self.cli("--db", self.db, fail=True)
        self.assertIn("ffprobe", self.cli("--media", self.root, fail=True, env={"PATH": ""}))
