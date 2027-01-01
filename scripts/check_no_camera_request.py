"""Check that no page of the native helper has the desktop ask for the camera (Linux only).

Run with python scripts/check_no_camera_request.py path/to/cloudstream-verify.
Local pages only, and a made-up desktop portal on a D-Bus of its own: no real camera and no real prompt.

What it protects: WebKitGTK asks the desktop for the camera as soon as a page lists the devices, without a click and
in hidden pages too. Nobody at the app asked for that, so capture is off in every page. A site check and a hidden
page each try; the portal counts who asks it.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer
from pathlib import Path

from check_verify_window import HOST, Helper, Page

INNER = "CS_CAMERA_CHECK_INNER"
PORTAL = "org.freedesktop.portal.Desktop"
CAMERA = "org.freedesktop.portal.Camera"
PAGE_SECS = 15
# How long after a page has asked WebKit may still pass the question on.
SETTLE_SECS = 2

TRY = """<title>Verification fixture</title><script>
(async () => {
    const has = !!navigator.mediaDevices;
    const tell = (step) => fetch('/tried/NAME', {method: 'POST', body: JSON.stringify({step, has})});
    await tell('began');
    const late = new Promise(done => setTimeout(done, 1500));
    if (has) await Promise.race([navigator.mediaDevices.enumerateDevices().catch(() => {}), late]);
    await tell('over');
})();
</script>"""


class CameraPage(Page):
    def do_GET(self):
        name = self.path.strip("/")
        if name == "check":
            self.html(TRY.replace("NAME", name), 403, {"cf-mitigated": "challenge"})
        elif name == "hidden":
            self.html(TRY.replace("NAME", name))
        else:
            self.html("")

    def do_POST(self):
        said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        name = self.path.rsplit("/", 1)[-1]
        self.server.tried.setdefault(name, {})[said["step"]] = said["has"]
        self.html("")


def start_portal():
    """Stands in for the desktop: a PC with a camera, whose portal notes every request for it."""
    import dbus
    import dbus.mainloop.glib
    import dbus.service
    from gi.repository import GLib

    asked = []
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    name = dbus.service.BusName(PORTAL, dbus.SessionBus())

    class Portal(dbus.service.Object):
        @dbus.service.method(CAMERA, in_signature="a{sv}", out_signature="o")
        def AccessCamera(self, options):
            asked.append(dict(options))
            return dbus.ObjectPath("/org/freedesktop/portal/desktop/request/check")

        @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
        def Get(self, interface, name):
            return self.GetAll(interface)[name]

        @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="s", out_signature="a{sv}")
        def GetAll(self, interface):
            return {"IsCameraPresent": True, "version": dbus.UInt32(1)} if interface == CAMERA else {}

    portal = Portal(name, "/org/freedesktop/portal/desktop")
    threading.Thread(target=GLib.MainLoop().run, daemon=True).start()
    return portal, asked


def wait_for(server, name):
    deadline = time.monotonic() + PAGE_SECS
    while "over" not in server.tried.get(name, {}):
        assert time.monotonic() < deadline, f"The {name} page did not get to ask: {server.tried}"
        time.sleep(0.05)


def check(helper, asked):
    server = helper.server
    helper.send("present", "cam", HOST, f"http://{HOST}:{server.server_port}/check", "GET", "0")
    body = f"id=hid\nurl=http://{HOST}:{server.server_port}/hidden\nmethod=GET\ninterceptUrl=never\ntimeoutMs=8000\n"
    pending = helper.folder / "resolve-hid.tmp"
    pending.write_text(body, encoding="utf-8")
    pending.rename(helper.folder / "resolve-hid.txt")
    helper.send("resolve", "hid")
    for name in ("check", "hidden"):
        wait_for(server, name)
    time.sleep(SETTLE_SECS)
    offered = [name for name, steps in server.tried.items() if steps["over"]]
    assert not asked, f"The desktop was asked for the camera {len(asked)} times; pages offered capture: {offered}"
    assert not offered, f"Pages are still offered capture: {offered}"


def run(path):
    portal, asked = start_portal()
    with ThreadingHTTPServer((HOST, 0), CameraPage) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        server.tried = {}
        threading.Thread(target=server.serve_forever, daemon=True).start()
        folder = Path(temporary)
        command = [path, "--exchange", folder, "--profile", folder / "profile", "--resolve-profiles", folder / "resolves", "--debug"]
        with subprocess.Popen(command, cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
            helper = Helper(proc, folder, server)
            try:
                check(helper, asked)
            except Exception:
                print("".join(helper.logs))
                raise
            finally:
                proc.stdin.close()
                proc.wait(timeout=10)
                server.shutdown()
    del portal
    print("No page had the desktop ask for the camera")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    path = parser.parse_args().helper.resolve()
    if INNER in os.environ:
        return run(path)
    again = ["dbus-run-session", "--", sys.executable, __file__, str(path)]
    sys.exit(subprocess.run(again, env={**os.environ, INNER: "1"}, check=False).returncode)


if __name__ == "__main__":
    main()
