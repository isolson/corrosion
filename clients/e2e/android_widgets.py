"""Bind both widgets in a temporary host on a disposable, signed-out API 34 phone emulator."""
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
import zipfile

import android_touch
import harness

HOST = "dev.fixture.shelf"


def build_host(directory):
    src = Path(__file__).resolve().parent / "widget-host"
    sdk = Path(os.environ["ANDROID_HOME"])
    tools = sdk / "build-tools" / "35.0.0"
    library = sdk / "platforms" / "android-35" / "android.jar"
    env = dict(os.environ, SIGNING_PASS=secrets.token_hex(20))

    def run(*args):
        subprocess.run(args, check=True, cwd=directory, env=env)

    run("javac", "-source", "8", "-target", "8", "-cp", library, "-d", ".", src / "Shelf.java")
    run(tools / "d8", "--lib", library, "--min-api", "26", "dev/fixture/shelf/Shelf.class")
    run(tools / "aapt2", "link", "-I", library, "--manifest", src / "AndroidManifest.xml", "-o", "unsigned.apk")
    with zipfile.ZipFile(directory / "unsigned.apk", "a") as apk:
        apk.write(directory / "classes.dex", "classes.dex")
    run(tools / "zipalign", "4", "unsigned.apk", "aligned.apk")
    run("keytool", "-genkeypair", "-keystore", "local.jks", "-alias", "fixture", "-storepass:env", "SIGNING_PASS",
        "-keypass:env", "SIGNING_PASS", "-dname", "CN=Fixture", "-keyalg", "RSA", "-validity", "1")
    run(tools / "apksigner", "sign", "--ks", "local.jks", "--ks-pass", "env:SIGNING_PASS",
        "--out", "host.apk", "aligned.apk")


def show_host(device):
    device.shell(f"am start -W -n {HOST}/.Shelf")
    time.sleep(1)


def views(device):
    data = device.adb("exec-out", "uiautomator", "dump", "/dev/tty")
    if "<hierarchy" not in data or "</hierarchy>" not in data:
        return []
    tree = ET.fromstring(data[data.index("<hierarchy"):data.index("</hierarchy>") + 12])
    return [(node.get("text"), list(map(int, re.findall(r"\d+", node.get("bounds", "")))))
            for node in tree.iter("node") if node.get("text")]


def check(device, state):
    auth = {"Cookie": state["cookie"]}
    base = state["baseURL"]
    _, _, body = harness.request(base, "GET", "/Items?Recursive=true&IncludeItemTypes=Movie", headers=auth)
    title = "Harbor Lights"
    movie = next(m for m in json.loads(body)["Items"] if m["Name"] == title)
    for path in ("Playing", "Playing/Progress", "Playing/Stopped"):
        status, _, _ = harness.request(base, "POST", "/Sessions/" + path,
                                        {"ItemId": movie["Id"], "PositionTicks": 200_000_000}, auth)
        if status != 204:
            raise RuntimeError("could not seed widget resume position")

    def click(index):
        show_host(device)
        for _ in range(6):
            content = views(device)
            targets = [bounds for label, bounds in content if label == title]
            if len(targets) == 2 and any(re.fullmatch(r"Artwork [2-9]", label) for label, _ in content):
                x, y, right, bottom = targets[index]
                device.shell(f"input tap {(x+right)//2} {(y+bottom)//2}")
                return
        raise RuntimeError("missing widget titles or artwork")

    android_touch.sign_in(device, state)
    device.find("Play|Resume")
    click(0)
    device.find("Mark as Watched|Watched")
    click(1)
    harness.wait_for(lambda: device.session("3|PLAYING", title), 20, "widget playback")
    device.key(4)
    time.sleep(1)
    device.shell(f"am start -W -a android.intent.action.VIEW -d corrosion://settings -p {android_touch.PACKAGE}")
    device.tap("Sign out")
    harness.wait_for(lambda: "search" not in device.shell(f"cmd shortcut get-shortcuts --flags 2 {android_touch.PACKAGE}"),
                     12, "signed-out shortcuts")
    show_host(device)
    labels = [label for label, _ in views(device)]
    if labels.count("Open Corrosion") != 2 or "Artwork 0" not in labels or title in labels:
        raise RuntimeError("widget data survived sign-out")
    print("Widget artwork, details, playback and sign-out passed")


def main():
    device = android_touch.Emulator(sys.argv[1], False)
    if device.tv or device.shell(f"pm list packages {HOST}").strip():
        raise RuntimeError("use a disposable phone emulator without the fixture host")
    with tempfile.TemporaryDirectory() as tmp:
        build_host(Path(tmp))
        device.adb("install", "--no-streaming", str(Path(tmp) / "host.apk"))
    try:
        device.shell(f"appwidget grantbind --package {HOST}")
        show_host(device)
        command = [sys.executable, harness.__file__, "--playback-sample"]
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as server:
            try:
                check(device, json.loads(server.stdout.readline()))
            finally:
                server.stdin.close()
    finally:
        device.shell(f"appwidget revokebind --package {HOST}")
        device.adb("uninstall", HOST)


if __name__ == "__main__":
    main()
