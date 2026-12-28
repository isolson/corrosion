"""UI and playback checks for a disposable API 34 phone or TV emulator."""
import argparse
import concurrent.futures
import json
import re
import shlex
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

import harness

PACKAGE = "io.github.isolson.corrosion.tv"


class Emulator:
    def __init__(self, serial, diagnostics=False):
        self.diagnostics = diagnostics
        self.serial = serial
        if not re.fullmatch(r"emulator-\d+", serial) or self.shell("getprop ro.kernel.qemu").strip() != "1":
            raise ValueError("use a local emulator")
        self.started = int(self.shell("date +%s"))
        self.hz = int(self.shell("getconf CLK_TCK"))
        self.tv = "android.software.leanback" in self.shell("pm list features")

    def adb(self, *cmd):
        return subprocess.check_output(["adb", "-s", self.serial, *cmd], text=True, timeout=90)

    def shell(self, cmd):
        return self.adb("shell", cmd)

    def key(self, *codes):
        self.shell("input keyevent " + " ".join(str(c) for c in codes))

    def launch(self, baseline=False):
        category = "LEANBACK_LAUNCHER" if self.tv else "LAUNCHER"
        intent = f"-a android.intent.action.MAIN -c android.intent.category.{category}"
        component = self.shell(f"pm resolve-activity --brief {intent} -p {PACKAGE}").strip().splitlines()[-1]
        if component not in (PACKAGE + "/.MainActivity", PACKAGE + "/.TvActivity"):
            raise RuntimeError(f"could not resolve the {category} activity")
        if self.tv and not baseline and component != PACKAGE + "/.TvActivity":
            raise RuntimeError("TV launcher must resolve the non-PiP activity")
        result = self.shell(f"am start -W {intent} -f 0x10200000 -n {component}")
        if "Error:" in result:
            raise RuntimeError(f"could not start the {category} activity")
        timing = re.search(r"TotalTime: (\d+)", result)
        if timing:
            print(f"Activity start {timing[1]} ms", flush=True)

    def find(self, pattern, *, holdable=False):
        # Keep the hierarchy (which includes the temporary code) in memory only.
        for _ in range(8):
            xml = self.adb("exec-out", "uiautomator", "dump", "/dev/tty")
            if "<hierarchy" in xml and "</hierarchy>" in xml:
                root = ET.fromstring(xml[xml.index("<hierarchy"):xml.index("</hierarchy>") + 12])
                for node in root.iter("node"):
                    if holdable and node.get("long-clickable") != "true":
                        continue
                    label = node.get("text") or node.get("content-desc", "")
                    if node.get("package") == PACKAGE and re.fullmatch(pattern, label):
                        return node
            time.sleep(1)
        raise RuntimeError(f"missing UI element matching {pattern}")

    def check_picture_hud(self, label):
        # A UIAutomator process can take longer to start than the three-second TV HUD.
        # Select reveals it. Info keeps it visible without pressing the picture action.
        self.key(23)
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            lookup = pool.submit(self.find, label)
            while not concurrent.futures.wait([lookup], timeout=1.5).done:
                self.key(165)
            lookup.result()
        if not self.session("3|PLAYING", "Sports Net"):
            raise RuntimeError("revealing the picture control paused the active stream")

    def tap(self, pattern):
        bounds = self.find(pattern).get("bounds")
        left, top, right, bottom = map(int, re.findall(r"\d+", bounds))
        start = time.monotonic()
        self.shell(f"input tap {(left + right) // 2} {(top + bottom) // 2}")
        return start

    def hold(self, pattern):
        bounds = self.find(pattern, holdable=True).get("bounds")
        left, top, right, bottom = map(int, re.findall(r"\d+", bounds))
        x, y = (left + right) // 2, (top + bottom) // 2
        self.shell(f"input swipe {x} {y} {x} {y} 900")

    def frames(self):
        layers = self.shell("dumpsys SurfaceFlinger --list").splitlines()
        for layer in layers:
            if f"SurfaceView[{PACKAGE}/" not in layer or "(BLAST)" not in layer:
                continue
            rows = self.shell("dumpsys SurfaceFlinger --latency " + shlex.quote(layer))
            times = [int(row.split()[1]) for row in rows.splitlines() if len(row.split()) == 3]
            times = sorted({t for t in times if 0 < t < 2**63 - 1})
            if times:
                return times
        return []

    def cpu_time(self):
        # /proc field 14 and 15 count app user and system time, excluding system codecs.
        stat = self.shell(f"cat /proc/$(pidof {PACKAGE})/stat").rsplit(")", 1)[1].split()
        return (int(stat[11]) + int(stat[12])) / self.hz

    def system_cpu(self):
        # Guest codec services and compositor, excluding host-side emulation.
        if not self.diagnostics:
            return {}
        result = {}
        stats = self.shell(
            'for n in media.swcodec mediaserver android.hardware.media.c2@1.0-service-goldfish surfaceflinger; '
            'do for p in $(pidof "$n"); do cat /proc/$p/stat 2>/dev/null; done; done'
        )
        for line in stats.splitlines():
            prefix, _, fields = line.rpartition(")")
            fields = fields.split()
            if len(fields) >= 13:
                result[prefix] = (int(fields[11]) + int(fields[12])) / self.hz
        return result

    def report_diagnostics(self, label, memory, start_cpu, end_cpu, elapsed):
        usage = [f"{key.split('(')[-1]}={(end_cpu[key] - start_cpu[key]) / elapsed:.0%}"
                 for key in start_cpu.keys() & end_cpu.keys()]
        print(f"{label} guest CPU: " + ", ".join(sorted(usage)), flush=True)
        self.report_memory(label, memory)
        gfx = self.shell(f"dumpsys gfxinfo {PACKAGE}")
        summary = re.findall(r"^(?:Total frames rendered|Janky frames|90th percentile): [0-9.()% ms]+$", gfx, re.MULTILINE)
        # Android emits a sentinel percentile even when no app UI frames were drawn.
        if summary and summary[0] == "Total frames rendered: 0":
            summary = summary[:1]
        print(f"{label} UI since reset: " + ", ".join(summary[:3]), flush=True)

    @staticmethod
    def report_memory(label, memory):
        for name in ("Java Heap", "Native Heap", "Code", "Stack", "Graphics", "Private Other", "System"):
            match = re.search(rf"^\s*{name}:\s+(\d+)", memory, re.MULTILINE)
            if match:
                print(f"{label} {name}: {int(match[1]) / 1024:.1f} MiB", flush=True)

    def report_decoder(self):
        # Limit output to the numeric summary emitted by benchmark builds in this app process.
        pid = int(self.shell(f"pidof {PACKAGE}").strip())
        lines = self.shell(f"logcat -d -v raw -T {self.started}.000 --pid={pid} -s CorrosionFrames:I")
        for line in lines.splitlines():
            if re.fullmatch(r"(vod|preview|live) (firstFrameMs=\d+|rebufferMs=\d+|rendered=\d+ dropped=\d+ maxConsecutiveDrops=\d+)", line):
                print("Media3 session " + line, flush=True)

    def sample(self, label, seconds=4, requested=None):
        # A paused or stale layer retains its last buffer history. Wait for actual presentation
        # before measuring steady playback. Poll inside SurfaceFlinger's 128-frame history.
        last = (self.frames() or [0])[-1]
        start = time.monotonic()
        while time.monotonic() - start < 45:
            time.sleep(0.1 if requested is not None else 0.5)
            warmup = [t for t in self.frames() if t > last]
            if requested is not None and len(warmup) >= 3:
                latency = (time.monotonic() - requested) * 1000
                print(f"{label} input to three fresh frames: {latency:.0f} ms", flush=True)
                requested = None
            if len(warmup) >= 15 and warmup[-1] - warmup[0] >= 2_000_000_000:
                break
        else:
            raise RuntimeError(f"{label} did not present fresh video frames")
        gap = max(b - a for a, b in zip(warmup, warmup[1:])) / 1e6
        print(f"{label} startup: longest gap {gap:.0f} ms", flush=True)
        times = [warmup[-1]]
        if self.diagnostics:
            self.shell(f"dumpsys gfxinfo {PACKAGE} reset")
        services = self.system_cpu()
        services_wall = time.monotonic()
        cpu, wall = self.cpu_time(), time.monotonic()
        while time.monotonic() - wall < seconds:
            time.sleep(1)
            history = self.frames()
            if history and history[0] > times[-1]:
                raise RuntimeError(f"{label} lost frame history or replaced its surface")
            times.extend(t for t in history if t > times[-1])
        elapsed = time.monotonic() - wall
        load = (self.cpu_time() - cpu) / elapsed
        end_services = self.system_cpu()
        services_elapsed = time.monotonic() - services_wall
        span = (times[-1] - times[0]) / 1e9
        if len(times) < 10 or span < elapsed - 1.5:
            raise RuntimeError(f"{label} stopped presenting frames")
        fps = (len(times) - 1) / span
        gap = max(b - a for a, b in zip(times, times[1:])) / 1e6
        memory = self.shell(f"dumpsys meminfo {PACKAGE}")
        pss = int(re.search(r"TOTAL PSS:\s+(\d+)", memory)[1])
        print(f"{label}: {len(times)} frames, {fps:.1f} fps, longest gap {gap:.0f} ms, "
              f"app CPU {load:.0%} of one core, PSS {pss / 1024:.1f} MiB", flush=True)

        if self.diagnostics:
            self.report_diagnostics(label, memory, services, end_services, services_elapsed)

    def pinned(self):
        return any(PACKAGE in line and "mode=pinned" in line.lower()
                   for line in self.shell("dumpsys activity activities").splitlines())

    def session(self, state, title=None):
        # Never print player metadata or URIs.
        dump = self.shell("dumpsys media_session")
        for part in dump.split("package=")[1:]:
            if not part.startswith(PACKAGE) or (title and title not in part):
                continue
            if re.search(r"state=PlaybackState \{state=" + "(?:" + state + ")", part):
                return True
        return False

    def session_count(self):
        return self.shell("dumpsys media_session").count("package=" + PACKAGE)

    def transport(self):
        if self.session_count() != 1:
            raise RuntimeError("expected a single full-screen media session")
        harness.wait_for(lambda: self.session("3|PLAYING"), 15, "playing session")
        self.key(127)
        harness.wait_for(lambda: self.session("2|PAUSED"), 15, "paused session")
        self.key(126)
        harness.wait_for(lambda: self.session("3|PLAYING"), 15, "resumed session")

    def phone_controls(self):
        # Android can consume the first navigation key after a swipe to establish keyboard focus.
        self.shell("input keyboard keyevent KEYCODE_TAB")
        self.shell("input keyboard keyevent KEYCODE_SPACE")
        harness.wait_for(lambda: self.session("2|PAUSED"), 10, "keyboard pause")
        self.shell("input keyboard keyevent KEYCODE_SPACE")
        harness.wait_for(lambda: self.session("3|PLAYING"), 10, "keyboard resume")
        if int(self.shell("getprop ro.build.version.sdk")) >= 34:
            self.key(127)
            harness.wait_for(lambda: self.session("2|PAUSED"), 10, "pause before choosing output")
            # Paused controls remain visible while the system inspects the hierarchy.
            bounds = self.find("Play").get("bounds")
            left, top, right, bottom = map(int, re.findall(r"\d+", bounds))
            y = (top + bottom) // 2
            self.shell(f"input swipe {(left + right) // 2} {y} 12 {y} 200")
            self.tap("Audio output")
            def focused(name):
                return any(name in line for line in self.shell("dumpsys window").splitlines()
                           if "mCurrentFocus=" in line)
            harness.wait_for(lambda: focused("MediaOutputDialog"), 10, "Android system output switcher")
            self.key(4)
            harness.wait_for(lambda: focused(PACKAGE), 10, "return keyboard focus to player")
            if not self.session("2|PAUSED") or self.session_count() != 1:
                raise RuntimeError("choosing output changed the paused playback session")
            self.key(126)
            harness.wait_for(lambda: self.session("3|PLAYING"), 10, "resume after output switcher")
        print("Keyboard transport and audio output checks passed", flush=True)

    def pip(self, label, used=None):
        self.key(3)
        harness.wait_for(self.pinned, 15, "phone PiP")
        self.sample(label + " PiP")
        if used:
            if used() != 1:
                raise RuntimeError("expected one live lease in PiP")
            self.key(127)
            harness.wait_for(lambda: self.session("2|PAUSED"), 15, "PiP pause")
            harness.wait_for(lambda: used() == 0, 15, "paused PiP lease release")
            if not self.pinned():
                raise RuntimeError("paused PiP window closed")
            self.key(126)
            harness.wait_for(lambda: used() == 1, 15, "PiP resume lease")
            self.sample(label + " PiP resumed")
        self.launch()
        harness.wait_for(lambda: not self.pinned(), 15, "full screen")
        self.sample(label + " restored")
        if self.session_count() != 1:
            raise RuntimeError("PiP restore must retain a single media session")
        if used:
            # A paused window can also be expanded before pressing Play.
            self.key(3)
            harness.wait_for(self.pinned, 15, "second phone PiP")
            self.key(127)
            harness.wait_for(lambda: used() == 0, 15, "suspend before expanding")
            self.launch()
            harness.wait_for(lambda: not self.pinned(), 15, "expand paused PiP")
            self.find("Resume live TV")
            if used() != 0 or self.session_count() != 1:
                raise RuntimeError("expanding paused PiP must stay paused with one session")
            self.tap("Resume live TV")
            harness.wait_for(lambda: used() == 1, 15, "resume after expanding")
            self.sample(label + " resumed full screen")


def check_tv_home(device, state, open_link):
    """Drive the stock API 34 Android TV launcher with the remote."""
    expected = set(state["titles"]["movies"] + state["titles"]["series"])

    def hierarchy():
        xml = device.adb("exec-out", "uiautomator", "dump", "/dev/tty")
        return ET.fromstring(xml[xml.index("<hierarchy"):xml.index("</hierarchy>") + 12])

    def labels(root):
        return {n.get("text") or n.get("content-desc") for n in root.iter("node")}

    def posters():
        grants = device.shell("dumpsys activity permissions")
        return set(re.findall(r"content://" + re.escape(PACKAGE) + r"\.posters/posters/[a-f0-9-]+\.jpg", grants))

    # A launcher package update can revoke its URI grants while a long playback check runs.
    # Foregrounding the signed-in app should restore the complete set on the current launcher.
    device.key(3)
    time.sleep(2)
    if "com.google.android.tvlauncher/.dialog.ShowDialogsActivity" in device.shell("dumpsys activity activities"):
        device.key(4)
        time.sleep(.5)
    device.launch()
    device.find("Play|Resume")
    harness.wait_for(lambda: len(posters()) == len(expected), 15, "profile poster grants")
    print(f"TV Home verified {len(expected)} poster grants", flush=True)
    device.key(3)
    time.sleep(2)
    for _ in range(8):
        root = hierarchy()
        focused = root.find(".//node[@focused='true']")
        if focused is not None and focused.get("package") == "com.google.android.tvlauncher":
            selected = labels(focused) & expected
            if selected:
                if len(selected) != 1 or not expected.issubset(labels(root)):
                    raise RuntimeError("TV Home did not show the seven synthetic movies and series")
                break
        device.key(20)
        time.sleep(.6)
    else:
        raise RuntimeError("Recently Added missing from Android TV Home")
    device.key(23)
    device.find(re.escape(selected.pop()))
    device.find("Favorite")
    open_link("settings")
    device.find("Sign out")
    # A TV Material button owns focus while its child text supplies its label.
    for _ in range(5):
        focused = hierarchy().find(".//node[@focused='true']")
        if focused is not None and "Sign out" in labels(focused):
            device.key(23)
            break
        if focused is not None and any((s or "").startswith("Autoplay") for s in labels(focused)):
            device.key(22)
        else:
            device.key(21, 21, 21, 21)
            time.sleep(.4)
            device.key(20)
        time.sleep(.5)
    else:
        raise RuntimeError("Sign out not reachable by remote")
    device.find("Sign in to your home cinema")
    harness.wait_for(lambda: not posters(), 10, "revoke TV poster grants")
    device.key(3)
    time.sleep(2)
    for _ in range(8):
        root = hierarchy()
        visible = labels(root)
        if expected & visible:
            raise RuntimeError("signed-out titles still visible on TV Home")
        if any("Choose the channels" in (s or "") or "Customize channels" in (s or "") for s in visible):
            break
        device.key(20)
        time.sleep(.6)
    else:
        raise RuntimeError("could not verify the end of the TV Home feed")
    print("TV Home, detail launch and sign-out checks passed", flush=True)


def check_links(device, state, used):
    def open_link(path):
        uri = shlex.quote("corrosion://" + path)
        result = device.shell(f"am start -W -a android.intent.action.VIEW -d {uri} -p {PACKAGE}")
        if "Error:" in result:
            raise RuntimeError("deep link did not resolve")

    if not device.tv:
        def published():
            result = device.shell(f"cmd shortcut get-shortcuts --flags 2 {PACKAGE}")
            return all(name in result for name in ("search", "movies", "shows", "live"))
        harness.wait_for(published, 10, "four launcher shortcuts")

    result = device.shell(f"am start -W -a android.intent.action.SEARCH --es query Blue -p {PACKAGE}")
    if "Error:" in result:
        raise RuntimeError("system search did not resolve")
    device.find("Blue Night")
    print("System search intent passed", flush=True)
    open_link("search?q=Harbor")
    device.find("Harbor Lights")
    if not device.tv:
        device.hold("Harbor Lights")
        device.tap("Add to favorites")
        device.hold("Harbor Lights")
        device.tap("Remove from favorites")
        device.hold("Harbor Lights")
        device.tap("More info")
        device.find("Mark as Watched|Watched")

        def title_requests():
            with open(state["requestsLog"], encoding="utf-8") as requests:
                return sum('"route":"/Items/{id}"' in line for line in requests)

        before = title_requests()
        w, h = map(int, re.findall(r"(\d+)x(\d+)", device.shell("wm size"))[-1])
        device.shell(f"input swipe {w//2} {h//4} {w//2} {4*h//5} 500")
        harness.wait_for(lambda: title_requests() > before, 10, "pull to refresh detail")
        print("Title actions and pull-to-refresh checks passed", flush=True)
    status, _, data = harness.request(state["baseURL"], "GET", "/LiveTv/Channels",
                                      headers={"Cookie": state["cookie"]})
    if status != 200:
        raise RuntimeError("missing synthetic channels")
    channels = {item["Name"]: item["Id"] for item in json.loads(data)["Items"]}
    for title in ("News", "Sports Net"):
        open_link("tune/" + channels[title])
        harness.wait_for(lambda: device.session("3|PLAYING", title), 20, "live deep link")
        if used() != 1 or device.session_count() != 1:
            raise RuntimeError("linked channel must own exactly one lease and media session")
    if device.tv:
        def tune_requests():
            with open(state["requestsLog"], encoding="utf-8") as requests:
                return sum('"/Items/{id}/PlaybackInfo"' in line for line in requests)

        # Open on Sports Net and dwell on News longer than the main guide's preview delay.
        before = tune_requests()
        device.key(82)
        device.find("Full guide")
        device.key(21)
        device.find(r"\d{1,2}:\d{2} [AP]M")
        device.key(19)
        time.sleep(3)
        if (used() != 1 or tune_requests() != before or device.session_count() != 1
                or not device.session("3|PLAYING", "Sports Net")):
            raise RuntimeError("browsing the full guide interrupted playback or tuned a preview")
        device.key(4)
        device.find("Full guide")
        device.key(4)
        time.sleep(.5)
        if not device.session("3|PLAYING", "Sports Net"):
            raise RuntimeError("closing the drawer exited live playback")
        device.key(82)
        device.find("Full guide")
        device.key(21)
        device.find(r"\d{1,2}:\d{2} [AP]M")
        device.key(19)
        time.sleep(.5)
        device.key(23)
        harness.wait_for(lambda: device.session("3|PLAYING", "News"), 15, "full guide tune")
        if used() != 1 or tune_requests() != before + 1:
            raise RuntimeError("full guide selection must tune exactly once")
        print("In-player guide checks passed", flush=True)
        open_link("tune/" + channels["Sports Net"])
        harness.wait_for(lambda: device.session("3|PLAYING", "Sports Net"), 20, "return to Sports Net")
        # Only Sports Net offers the alternate. Check real frames on both promoted surfaces,
        # a single session, and release of the outgoing lease before the next change.
        for label, scene in (("Better Picture", "Sharp feed"), ("1080p60", "Standard feed")):
            time.sleep(4)
            device.check_picture_hud(label)
            # Exercise two Select presses starting from hidden controls.
            time.sleep(4)
            device.key(23)
            time.sleep(.5)
            device.key(23)
            harness.wait_for(lambda: used() == 2, 10, "parallel picture load")
            if device.session_count() != 1 or not device.session("3|PLAYING", "Sports Net"):
                raise RuntimeError("picture change interrupted active session")
            harness.wait_for(lambda: used() == 1, 15, "outgoing picture release")
            device.sample(scene, 3)
            if device.session_count() != 1 or not device.session("3|PLAYING", "Sports Net"):
                raise RuntimeError("picture change lost the session")
        device.check_picture_hud("Better Picture")
        print("Better Picture checks passed", flush=True)
    open_link("movies")
    harness.wait_for(lambda: used() == 0 and device.session_count() == 0, 15, "link out of live playback")
    device.find("Play|Resume")
    if not device.tv:
        device.shell("input keyboard keycombination 113 55")  # Ctrl+comma
        device.tap("Sign out")
        harness.wait_for(lambda: not published(), 10, "remove signed-out shortcuts")
    else:
        check_tv_home(device, state, open_link)
    device.key(3)
    print("Deep link checks passed", flush=True)


def sign_in(device, state, baseline=False):
    remote = baseline or device.tv
    device.launch(baseline)
    field = "Server, e.g. tv.example.com"
    landscape = not device.tv and "lock 1" in device.shell("wm user-rotation")
    if remote or landscape:
        # A landscape IME can obscure the entire sign-in form.
        time.sleep(2)
        if "mInputShown=true" in device.shell("dumpsys input_method"):
            device.key(4)
        device.find(field)
    else:
        device.tap(field)
    port = int(state["baseURL"].rsplit(":", 1)[1])
    address = f"http://10.0.2.2:{port}"
    device.shell(f"input text {address}")
    device.find(re.escape(address))
    device.key(66)
    if remote:
        device.find("Get a code")
        device.key(23)
    else:
        device.tap("Get a code")
    code = device.find(r"\d{6}").get("text")
    status, _, _ = harness.request(state["baseURL"], "POST", "/QuickConnect/Authorize",
                                   {"code": code, "user_id": state["adminId"]},
                                   {"Cookie": state["cookie"]})
    if status != 200:
        raise RuntimeError(f"Quick Connect authorization returned {status}")


def run(device, state, baseline, links_only=False):
    def used():
        status, _, data = harness.request(state["baseURL"], "GET", "/LiveTv/Status",
                                          headers={"Cookie": state["cookie"]})
        if status != 200:
            raise RuntimeError(f"Live TV status returned {status}")
        return json.loads(data)["Used"]

    remote = baseline or device.tv
    sign_in(device, state, baseline)
    if links_only:
        device.find("Play")
        check_links(device, state, used)
        return
    if device.diagnostics:
        device.find("Play")
        device.report_memory("Home", device.shell(f"dumpsys meminfo {PACKAGE}"))
    if remote:
        device.find("Play")
        requested = time.monotonic()
        device.key(23)
    else:
        requested = device.tap("Play")
    device.sample("VOD", 12, requested)
    if device.diagnostics:
        device.sample("VOD sustained", 12)
    if not baseline:
        device.transport()
        if device.tv:
            device.key(82)
            device.find("Playback options")
            device.key(4)
            time.sleep(0.5)
        else:
            device.phone_controls()
            device.pip("VOD")
    device.key(4)
    device.find("Live TV")
    if not baseline:
        harness.wait_for(lambda: device.session_count() == 0, 10, "VOD session release")
    if remote:
        device.key(19, 22, 22, 23)
        device.find("News")
        requested = time.monotonic()
        device.key(20)
        device.sample("Guide preview", 8, requested)
        if device.session_count() or used() != 1:
            raise RuntimeError("expected one muted preview lease without a media session")
        requested = time.monotonic()
        device.key(23)
    else:
        device.tap("Live TV")
        requested = device.tap("News")
    device.sample("Live TV", 10, requested)
    if device.diagnostics:
        device.sample("Live TV sustained", 10)
    if used() != 1:
        raise RuntimeError("expected a single live lease")
    if not baseline:
        device.transport()
        if device.tv:
            device.key(23)
            harness.wait_for(lambda: device.session("2|PAUSED"), 15, "TV center pause")
            device.key(23)
            harness.wait_for(lambda: device.session("3|PLAYING"), 15, "TV center resume")
            harness.wait_for(lambda: device.session("3|PLAYING", "News"), 10, "news metadata")
            device.key(19, 19)
            time.sleep(0.25)
            device.key(4)
            time.sleep(1.5)
            if not device.session("3|PLAYING", "News") or used() != 1:
                raise RuntimeError("cancelled channel picker changed the stream")
            device.key(19, 19, 23)
            harness.wait_for(lambda: device.session("3|PLAYING", "Sports Net"), 15, "picker Select")
            device.sample("TV channel change")
            device.key(20, 20)
            harness.wait_for(lambda: device.session("3|PLAYING", "News"), 15, "picker auto-tune")
            if used() != 1:
                raise RuntimeError("channel picker left extra leases")
            device.key(82)
            device.find("Sports Net")
            device.key(4)
        else:
            device.pip("Live TV", used)
            if used() != 1:
                raise RuntimeError("PiP did not restore one lease")
            device.key(127)
            harness.wait_for(lambda: device.session("2|PAUSED"), 15, "pause before Home")
    device.key(3)
    harness.wait_for(lambda: used() == 0, 20, "lease release on Home")
    if not baseline:
        harness.wait_for(lambda: device.session_count() == 0, 10, "live session release")
    if device.pinned():
        raise RuntimeError("unexpected PiP on Home")
    if device.diagnostics:
        device.report_decoder()
    print("Playback and lease checks passed", flush=True)
    if not baseline:
        check_links(device, state, used)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", help="emulator-5554, for example")
    parser.add_argument("--baseline", action="store_true", help="use D-pad and skip new media integration checks")
    parser.add_argument("--diagnostics", action="store_true", help="include guest codecs, graphics and heap breakdown")
    parser.add_argument("--links-only", action="store_true", help="check links after signing in and skip benchmarks")
    args = parser.parse_args()
    device = Emulator(args.serial, args.diagnostics)
    command = [sys.executable, harness.__file__]
    if not args.links_only:
        command.append("--playback-sample")
    with subprocess.Popen(command, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as server:
        try:
            run(device, json.loads(server.stdout.readline()), args.baseline, args.links_only)
        finally:
            server.stdin.close()


if __name__ == "__main__":
    main()
