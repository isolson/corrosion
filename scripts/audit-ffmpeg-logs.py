"""Count Jellyfin FFmpeg logs from the last 30 days by mode: encoded, copy or unknown.

Usage: python3 scripts/audit-ffmpeg-logs.py /audit/logs
Read-only. Prints only counts.
"""

from collections import Counter
from pathlib import Path
import re, sys, time

counts = Counter()
now = time.time()
for log in Path(sys.argv[1]).rglob("FFmpeg.*.log"):
    if not log.is_file() or not 0 <= now - log.stat().st_mtime < 30 * 86400:
        continue
    modes = set()
    with log.open(errors="replace") as lines:
        for line in lines:
            if not re.match(r"\s*Stream #.* -> #", line):
                continue
            if "(copy)" in line:
                modes.add("copy")
            elif re.search(r"\(.* -> .*\)", line):
                modes.add("encode")
    counts["encoded" if "encode" in modes else "copy" if modes else "unknown"] += 1
print(dict(counts))
