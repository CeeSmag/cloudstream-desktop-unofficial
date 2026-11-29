"""Whose fault a failed smoke step is: ours (the app or its sidecar), the site's, or nobody's.

Pure: the text of the error (the sidecar's `{"type", "message"}`, a decode reason, a timeout) plus
the sidecar's stderr for that call go in, a kind and a short signature come out. When nothing
matches, the answer is `app`, so an unknown failure is looked at instead of hidden.
"""

import json
import re
from pathlib import Path

APP = "app"
SITE = "site"
CLOUDFLARE = "cloudflare"
TIMEOUT = "timeout"
EMPTY = "empty"

# Most severe first; a plugin's verdict is the worst kind among its steps.
SEVERITY = [APP, TIMEOUT, SITE, CLOUDFLARE, EMPTY]

# Code the runtime lacks or got wrong: a missing stub member or class, a stub that is not done,
# a type the stubs got wrong, or the sandbox refusing something.
APP_PATTERNS = [
    r"NoSuchMethodError", r"NoSuchFieldError", r"NoClassDefFoundError", r"ClassNotFoundException",
    r"AbstractMethodError", r"IncompatibleClassChangeError", r"UnsatisfiedLinkError",
    r"VerifyError", r"LinkageError", r"ExceptionInInitializerError",
    r"PluginSecurity\w*Exception", r"RequiresPermissionException", r"SecurityBlocked",
    r"NotImplementedError", r"unknown method",
]

# Packages that are ours (Android stubs, the plugin runtime, the sidecar): an exception thrown
# first in one of them is our fault whatever its type.
OUR_PACKAGES = ("android.", "androidx.", "com.google.android.", "com.lagradost.runtime.", "sidecar.")
FIRST_FRAME = re.compile(r"(?:Error|Exception)\b[^\n]*\n\s+at ([\w.$]+)\(")

# The site or the network: the host is gone, refuses, is slow, or changed its pages.
SITE_PATTERNS = [
    r"UnknownHostException", r"ConnectException", r"SocketTimeoutException", r"NoRouteToHostException",
    r"SSLHandshakeException", r"SSLPeerUnverifiedException", r"SSLException", r"EOFException",
    r"Connection reset", r"connection refused", r"timed? ?out",
    r"\b(HTTP|code|status)[ =:]*(403|404|410|429|451|5\d\d)\b", r"\bResponse code: (403|404|451|5\d\d)\b",
    r"JsonParseException", r"JsonMappingException", r"MismatchedInputException",
    r"IndexOutOfBoundsException", r"NoSuchElementException", r"NumberFormatException",
    r"NullPointerException", r"KotlinNullPointerException",
]

CLOUDFLARE_PATTERNS = [r"Cloudflare verification of [\w.-]+ was not completed", r"\bCloudflare\b.*challenge"]

# Lines that say which class failed, kept short for grouping ("NoSuchMethodError android.x.Y.z").
SIGNATURE = re.compile(r"([A-Z]\w*(?:Error|Exception))[:\s]+([^\n]{0,140})")


def _matches(patterns: list[str], text: str) -> bool:
    return any(re.search(pattern, text, re.IGNORECASE if pattern.islower() else 0) for pattern in patterns)


def signature(text: str) -> str:
    """A short, stable label for grouping the same failure across plugins."""
    found = SIGNATURE.search(text)
    if not found:
        return text.strip().splitlines()[0][:160] if text.strip() else "no detail"
    detail = re.sub(r"https?://\S+", "<address>", found.group(2)).strip()
    detail = re.sub(r"\b[0-9a-f]{8}-[0-9a-f-]{27}\b", "<id>", detail)
    return f"{found.group(1)} {detail}".strip()


def thrown_in_our_code(text: str) -> bool:
    """True when the first stack frame under an exception is in one of our packages."""
    return any(frame.startswith(OUR_PACKAGES) for frame in FIRST_FRAME.findall(text))


def classify(error_text: str, stderr: str = "") -> str:
    """The kind of one failed step, from its error and the sidecar's stderr for that call."""
    text = f"{error_text}\n{stderr}"
    if _matches(CLOUDFLARE_PATTERNS, text):
        return CLOUDFLARE
    if _matches(APP_PATTERNS, text) or thrown_in_our_code(text):
        return APP
    if _matches(SITE_PATTERNS, text):
        return SITE
    return APP


EXCEPTION_LINE = re.compile(r"[\w.$]*(?:Error|Exception)\b[^\n]*")

# Lines that look like errors but change nothing; a step's hint never comes from one. Each entry
# says why it is harmless, so it is never added to hide a real failure.
HARMLESS_NOTICES = [
    (r"Exception in NiceHttp: Failed to get \.source with reflection",
     "NiceHttp prints it when a response body is not okhttp's own class, then reads the body the "
     "ordinary way (OkioHelper); the text arrives whole"),
]


def is_harmless(line: str) -> bool:
    return any(re.search(pattern, line) for pattern, _ in HARMLESS_NOTICES)


def hint_from_stderr(stderr: str) -> str | None:
    """The line of a step's stderr that best says why it found nothing: one of ours first, else
    the first exception; None when the sidecar printed no exception."""
    lines = [found.group(0).strip() for found in EXCEPTION_LINE.finditer(stderr)
             if not is_harmless(found.group(0))]
    ours = [line for line in lines if _matches(APP_PATTERNS, line)]
    return (ours or lines or [None])[0]


def classify_timeout(stderr: str) -> str:
    """A call that never answered: the stderr may still say why; otherwise it is reported as a
    timeout (most are slow sites, but they are listed for a look, not counted as fine)."""
    if _matches(CLOUDFLARE_PATTERNS, stderr):
        return CLOUDFLARE
    if _matches(APP_PATTERNS, stderr):
        return APP
    return TIMEOUT


def worst(kinds: list[str]) -> str | None:
    """The most severe kind, or None when there is none (every step worked)."""
    present = [kind for kind in SEVERITY if kind in kinds]
    return present[0] if present else None


def load_known_regional(path: Path) -> list[dict]:
    """The plugins a person marked as working only in some places (`known_regional.json` in
    local_data; none when this PC has no such file)."""
    if not path.is_file():
        return []
    entries = json.loads(path.read_text(encoding="utf-8"))
    for entry in entries:
        if not entry.get("internalName") or not entry.get("repository") or not entry.get("reason"):
            raise ValueError(f"{path.name}: every entry needs internalName, repository and reason: {entry}")
    return entries


def expected_reason(listing: dict, regional: list[dict]) -> str | None:
    """Why this plugin may fail without it being anyone's bug here, or None."""
    name = (listing.get("internalName") or listing.get("name") or "").lower()
    repository = (listing.get("_source_repo_url") or "").lower()
    for entry in regional:
        if entry["internalName"].lower() == name and entry["repository"].lower() in repository:
            return f"region-locked: {entry['reason']}"
    if listing.get("status") == 0:
        return "marked down by its author (status 0)"
    return None
