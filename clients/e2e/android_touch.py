"""Portrait regression check on a fresh Android phone emulator with Corrosion installed."""
import argparse
import json
import re
import shlex
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

import harness

PACKAGE = "io.github.isolson.corrosion.tv"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", help="emulator-5554, for example")
    args = parser.parse_args()
    if not re.fullmatch(r"emulator-\d+", args.serial):
        parser.error("use a local emulator")

    def adb(*cmd):
        return subprocess.check_output(["adb", "-s", args.serial, *cmd], text=True, timeout=60)

    def find(pattern):
        # Keep the hierarchy (which includes the temporary code) in memory only.
        for _ in range(8):
            xml = adb("exec-out", "uiautomator", "dump", "/dev/tty")
            if "<hierarchy" in xml and "</hierarchy>" in xml:
                root = ET.fromstring(xml[xml.index("<hierarchy"):xml.index("</hierarchy>") + 12])
                for node in root.iter("node"):
                    if node.get("package") == PACKAGE and re.fullmatch(pattern, node.get("text", "")):
                        return node
            time.sleep(1)
        raise RuntimeError(f"missing UI element matching {pattern}")

    def tap(pattern):
        bounds = find(pattern).get("bounds")
        left, top, right, bottom = map(int, re.findall(r"\d+", bounds))
        adb("shell", "input", "tap", str((left + right) // 2), str((top + bottom) // 2))

    def presented_frames():
        layers = adb("shell", "dumpsys SurfaceFlinger --list").splitlines()
        for layer in layers:
            if f"SurfaceView[{PACKAGE}/" not in layer or "(BLAST)" not in layer:
                continue
            rows = adb("shell", "dumpsys SurfaceFlinger --latency " + shlex.quote(layer))
            times = [int(row.split()[1]) for row in rows.splitlines() if len(row.split()) == 3]
            times = [t for t in times if 0 < t < 2**63 - 1]
            if len(times) >= 10 and times[-1] > times[0]:
                fps = (len(times) - 1) * 1e9 / (times[-1] - times[0])
                print(f"Live TV presented {len(times)} frames at {fps:.1f} fps")
                return True
        return False

    with subprocess.Popen([sys.executable, harness.__file__], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as server:
        try:
            state = json.loads(server.stdout.readline())
            port = state["baseURL"].rsplit(":", 1)[1]
            adb("shell", "am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
            tap("Server, e.g. tv.example.com")
            adb("shell", f"input text http://10.0.2.2; sleep 1; input text :{int(port)}; sleep 1; input keyevent 66")
            tap("Get a code")
            code = find(r"\d{6}").get("text")
            status, _, _ = harness.request(state["baseURL"], "POST", "/QuickConnect/Authorize",
                                           {"code": code, "user_id": state["adminId"]},
                                           {"Cookie": state["cookie"]})
            if status != 200:
                raise RuntimeError(f"Quick Connect authorization returned {status}")
            find("Play")
            tap("Live TV")
            tap("News")
            harness.wait_for(presented_frames, 45, "live video frames")
        finally:
            server.stdin.close()


if __name__ == "__main__":
    main()
