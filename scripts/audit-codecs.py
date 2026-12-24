"""Count media files by container, stream codecs and audio channels with ffprobe.

Usage: python3 scripts/audit-codecs.py /media
Read-only. Prints only counts. Omits filenames, paths, tags and probe errors.
"""

from collections import Counter
from pathlib import Path
import json, subprocess, sys

counts = Counter()
for path in Path(sys.argv[1]).rglob("*"):
    if path.suffix.lower() not in {".mp4", ".m4v", ".mov", ".mkv", ".webm", ".avi", ".ts"}:
        continue
    if path.is_symlink() or not path.is_file():
        continue
    result = subprocess.run([
        "ffprobe", "-v", "quiet", "-protocol_whitelist", "file",
        "-show_entries", "format=format_name:stream=codec_type,codec_name,channels",
        "-of", "json", str(path.absolute())
    ], stdout=subprocess.PIPE)
    if result.returncode:
        counts["unknown"] += 1
        continue
    data = json.loads(result.stdout)
    row = [data["format"]["format_name"]]
    for stream in data["streams"]:
        kind = stream.get("codec_type", "unknown")
        codec = stream.get("codec_name", "unknown")
        channels = f'/{stream.get("channels", "?")}ch' if kind == "audio" else ""
        row.append(f"{kind}={codec}{channels}")
    counts[" ".join(row)] += 1
for row, count in counts.most_common():
    print(count, row)
