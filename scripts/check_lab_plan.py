"""What scripts/check_lab.py decides, without its window: which site meets which version next, what the helper's
log says of a check, and what the results mean. Pure, so that it is tested on every system."""

import re
from collections import Counter
from dataclasses import dataclass, field
from urllib.parse import urlsplit


@dataclass(frozen=True)
class Version:
    """One way to run a check. `without` names what the lab helper leaves out (`additions.rs`)."""

    key: str
    title: str
    helper: str
    without: tuple = ()
    used_browser: bool = False

    @property
    def hears_boxes(self):
        return self.helper != "before" and "script" not in self.without


BASE = ("script", "dark", "out-of-sight")
VERSIONS = {version.key: version for version in (
    Version("before", "Old program, before 25 December", "before"),
    Version("now", "Program as it is now", "now"),
    Version("seen", "Now, but the page starts in view", "lab", ("out-of-sight",)),
    Version("no-script", "Now, but without our script", "lab", ("script",)),
    Version("no-dark", "Now, but without asking for dark", "lab", ("dark",)),
    Version("none", "Now, without all of these", "lab", BASE),
    Version("late", "Same, and page shown late as before", "lab", (*BASE, "shown-first")),
    Version("used", "Now, with the app's own browser data", "now", used_browser=True),
)}
SINGLES = ("seen", "no-script", "no-dark")

ITSELF, TICKED, REFUSED, NO_BOX, STUCK = "by itself", "after a tick", "refused", "no box", "no answer"
NO_CHECK, SKIPPED, BROKEN = "no check", "skipped", "did not work"
LET_IN, NOT_LET_IN = (ITSELF, TICKED), (REFUSED, NO_BOX, STUCK)
MAX_REFUSED = 2


@dataclass
class Result:
    """How one site took one version."""

    site: str
    version: str
    outcome: str
    ticks: int = 0
    pages: int = 0
    refused: int = 0
    seconds: float = 0.0
    boxes: int | None = None  # None: this version does not hear of boxes
    note: str = ""

    @property
    def is_in(self):
        """True when the site let the browser in, False when not, None when the run does not tell."""
        return True if self.outcome in LET_IN else False if self.outcome in NOT_LET_IN else None


# --- the list of sites and the log ----------------------------------------------------------------


def read_sites(text):
    """The addresses in `text`, one a line and one for each site."""
    sites = {}
    for line in text.lstrip("\ufeff").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        address = line if "://" in line else f"https://{line}"
        parts = urlsplit(address)
        if parts.scheme in ("http", "https") and parts.hostname and not parts.username and not re.search(r"\s", address):
            sites.setdefault(parts.hostname, address)
    return sites


OCTET = r"(?:25[0-5]|2[0-4]\d|1?\d?\d)"
CLEANERS = (
    (re.compile(r"(https?://[^\s/\"'?#]+)[/?#][^\s\"']*"), r"\1/..."),
    (re.compile(r"(cf_clearance|__cf_bm|token)=[^\s;,\]\"']+", re.I), r"\1=..."),
    (re.compile(rf"(?<![\d.]){OCTET}(?:\.{OCTET}){{3}}(?![\d.])"), "[ip]"),
    (re.compile(r"(?<![\w:.])(?:[0-9a-f]{1,4}:){3,7}[0-9a-f:]*[0-9a-f](?![\w:])|(?<![\w:])[0-9a-f]{1,4}::[0-9a-f:]+", re.I), "[ip]"),
)


def clean(line):
    """`line` without anything that could let somebody in or tell who the viewer is. The helpers do not write such
    things; this is for the case that one does."""
    if line.startswith("passed\t"):
        return "\t".join(line.split("\t")[:3])
    for pattern, words in CLEANERS:
        line = pattern.sub(words, line)
    return line


OLD_PAGE = re.compile(r"verification main response .*document=DocumentId\((\d+)\) .*challenged=true body=Html")
NEW_PAGE = re.compile(r"check: answered: \d+ a challenge page\b.* page=(\d+)")
ANNOUNCED = re.compile(r"check lab: checks without \[([\w,-]*)\]")


@dataclass
class Course:
    """The course of one check, from the helper's lines and the presses on the card."""

    hears_boxes: bool
    pages: list = field(default_factory=list)
    ticks: int = 0
    refused: int = 0
    boxes: int = 0
    is_pressed: bool = False
    has_box: bool = False
    is_shown: bool = False
    without: str | None = None

    def hear(self, line):
        """Reads one line of the helper; True when something moved on."""
        if found := ANNOUNCED.search(line):
            self.without = found[1]
        elif found := OLD_PAGE.search(line) or NEW_PAGE.search(line):
            return self._page(int(found[1]))
        elif "check: its box waits for a tick" in line:
            self.boxes += 1
            self.has_box = True
            return True
        elif "check: the viewer ticked the box" in line or "check: the viewer pressed in the page" in line:
            return self.press()
        elif line.startswith("shown\t"):
            self.is_shown = True
            return True
        return False

    def _page(self, number):
        if number in self.pages:
            return False  # the browser asked for the same page twice, to say more of itself
        self.pages.append(number)
        self.refused += self.is_pressed
        self.is_pressed = self.has_box = False
        return True

    def press(self):
        """The viewer pressed on the card. Before a box is there it is no answer, where that is known."""
        if not self.pages or self.is_pressed or (self.hears_boxes and not self.has_box):
            return False
        self.is_pressed = True
        self.ticks += 1
        return True

    def passed(self):
        """What a pass means."""
        return NO_CHECK if not self.pages else TICKED if self.ticks else ITSELF

    def failed(self, reason):
        """What the helper's word that a check ended without a pass means: the outcome and a note."""
        if "does not accept" in reason:
            return REFUSED, ""
        if "did not get any further" in reason:
            return NO_BOX, ""
        if "could not confirm" in reason:
            return BROKEN, "blocked by the site"
        return BROKEN, clean(reason)

    def ran_out(self):
        """What it means that nothing more happened."""
        if not self.pages:
            return BROKEN, "the site did not answer"
        if self.is_pressed:
            return STUCK, "nothing came after the tick"
        if self.has_box:
            return SKIPPED, "nobody ticked the box"
        return NO_BOX, "" if self.hears_boxes else "not known for sure"


# --- which run comes next --------------------------------------------------------------------------


@dataclass(frozen=True)
class Verdict:
    sentence: str
    more: str = ""


class Plan:
    """The runs of one test. The old program and the present one meet every site; what follows depends on them."""

    def __init__(self, sites, is_dark=False, has_used_browser=True):
        self.sites = list(sites)
        self.singles = [key for key in SINGLES if not (is_dark and key == "no-dark")]
        self.has_used_browser = has_used_browser
        self.results = []
        self.stage = "pair"
        pair = ("before", "now")
        self.queue = [(site, pair[(place + turn) % 2]) for turn in range(2) for place, site in enumerate(self.sites)]

    def next(self):
        """The site and the version of the next run; None at the end."""
        while not self.queue and self.stage != "end":
            self._go_on()
        return self.queue[0] if self.queue else None

    def add(self, result):
        self.queue.pop(0)
        self.results.append(result)

    def leave_out_used(self):
        """The app's own browser data cannot be had."""
        self.has_used_browser = False
        self.queue = [run for run in self.queue if run[1] != "used"]

    def progress(self):
        """The number of the run under way and how many there are, as far as is known."""
        done = len(self.results)
        return min(done + 1, done + len(self.queue)), done + len(self.queue)

    # What the first two rounds say of a site.

    def _pair(self, site):
        said = {result.version: result.is_in for result in self.results[:2 * len(self.sites)] if result.site == site}
        return said.get("before"), said.get("now")

    def like(self, before, now):
        return [site for site in self.sites if self._pair(site) == (before, now)]

    def refused_used(self):
        """The sites that let an empty browser in, but not the app's own."""
        return [result.site for result in self.results if result.version == "used" and result.is_in is False]

    def _later(self, version):
        """What `version` met after the first two rounds."""
        later = self.results[2 * len(self.sites):]
        return [result.is_in for result in later if result.version == version]

    def gets_in(self, version):
        """Whether the later runs of `version` got in, by most of them; None when they do not tell."""
        known = Counter(self._later(version))
        return None if known[True] == known[False] else known[True] > known[False]

    def _rounds(self, versions, sites, turn=0):
        """Every version once, each on another site than the one before, in another order each turn."""
        order = [versions[(place + turn) % len(versions)] for place in range(len(versions))]
        return [(sites[(versions.index(version) + turn) % len(sites)], version) for version in order]

    def _missing(self, versions, sites):
        """Two runs for each version, and a third one where they do not agree or do not tell."""
        first = [version for version in versions if not self._later(version)]
        if first:
            return self._rounds(first, sites) + self._rounds(first, sites, turn=1)
        again = [version for version in versions if len(self._later(version)) == 2 and self.gets_in(version) is None]
        return self._rounds(again, sites, turn=2) if again else []

    def _go_on(self):
        differs = self.like(True, False)
        if self.stage == "pair":
            if differs and len(differs) > len(self.like(False, True)):
                self.stage = "singles"
            elif self.like(True, True) and not differs and not self.like(False, True) \
                    and len(self.like(True, True)) > len(self.like(False, False)):
                self.stage = "used"
            else:
                self.stage = "end"
            if self.stage == "used" and self.has_used_browser:
                self.queue = [(site, "used") for site in self.like(True, True)]
        elif self.stage == "used":
            # Those were third visits. A site that got stricter meanwhile refuses an empty browser now as well.
            refused = self.refused_used()
            self.queue = self._missing(("now",), refused) if refused else []
            if not self.queue:
                self.stage = "end"
        elif self.stage == "singles":
            self.queue = self._missing(self.singles, differs)
            if not self.queue:
                self.stage = "again" if any(self.gets_in(key) for key in self.singles) else "together"
        elif self.stage == "together":
            self.queue = self._missing(("none", "late"), differs)
            if not self.queue:
                self.stage = "again" if self.gets_in("none") or self.gets_in("late") else "old again"
        else:
            # Whoever made the difference before has to make it once more, now that the sites know the viewer better.
            self.queue = self._missing(("now" if self.stage == "again" else "before",), differs)
            if not self.queue:
                self.stage = "end"

    # What it all means.

    def verdict(self, is_stopped=False):
        if is_stopped and self.stage != "end":
            told = [f"{VERSIONS[key].title}: {self._count(key)}" for key in ("before", "now") if self._count(key)]
            answer = "it has no answer yet" if self.stage == "pair" else "it has not found the cause yet"
            return Verdict(f"The test was stopped before its end, so {answer}.", f"So far: {'; '.join(told)}." if told else "")
        differs, turned = self.like(True, False), self.like(False, True)
        if differs and len(differs) > len(turned):
            return self._cause(len(differs))
        if differs or turned:
            return Verdict("The sites were let in or refused now in one program, now in the other, so the change of 25 December "
                           "does not explain it.", "What the sites answer seems to change from visit to visit.")
        both_in, both_out = self.like(True, True), self.like(False, False)
        if len(both_in) > len(both_out):
            return self._all_well(len(both_in))
        if both_out:
            return Verdict("The old program is refused as well, so the change of 25 December is not the cause.",
                           "The connection is the suspect now, for instance the VPN's address. Try once more with the VPN off or "
                           "at another place.")
        return Verdict("No answer: no site asked for a check, or none was finished, in both programs.",
                       "Try again later, or with the VPN as it was when the checks were refused.")

    def _count(self, version):
        known = Counter(result.is_in for result in self.results if result.version == version)
        return f"{known[True]} let in, {known[False]} not" if known[True] + known[False] else ""

    def _all_well(self, count):
        used = self._later("used")
        sites = "1 site" if count == 1 else f"{count} sites"
        if refused := self.refused_used():
            where = f"Not let in with it: {len(refused)} of {len(used)} sites."
            if self.gets_in("now") is not True:
                return Verdict("The app's own browser data was refused, but at the end an empty browser was too, so this test "
                               "proves nothing.", f"{where} The sites may have become stricter with every visit.")
            return Verdict("Both programs get in with an empty browser, but not everywhere with the app's own browser data: what "
                           "it kept from before is the cause.", where)
        if True in used:
            return Verdict("Both programs get in, also with the app's own browser data, so nothing was wrong during this test.",
                           f"{sites} let both in. The cause has to be something that was different when checks were refused, "
                           "for instance the VPN's address.")
        tried = ("With the app's own browser data no site asked for a check." if NO_CHECK in
                 [result.outcome for result in self.results if result.version == "used"] else
                 "The app's own browser data was not tried.")
        return Verdict("Both programs get in with an empty browser, so the change of 25 December is not the cause.",
                       f"{sites} let both in. {tried}")

    def _cause(self, count):
        names = {"seen": "that the page starts out of sight", "no-script": "our script in the page",
                 "no-dark": "that pages are asked for in dark"}
        found = [names[key] for key in self.singles if self.gets_in(key)]
        total = "1 site" if len(self.sites) == 1 else f"{len(self.sites)} sites"
        where = f"The old program got in on {count} of {total} where the present one did not."
        again = self.gets_in("now")
        if found or self.gets_in("none") or self.gets_in("late"):
            if again is not False:
                return Verdict("The present program was refused first and let in later, so this test proves nothing.",
                               f"{where} When it was tried once more it got in too.")
            if len(found) == 1:
                return Verdict(f"The cause is {found[0]}: without it the checks pass.", self._sure(where, "now", *self.singles))
            if found:
                return Verdict(f"Two things have to come together: {' and '.join(found)}. Without either the checks pass.",
                               self._sure(where, "now", *self.singles))
            if self.gets_in("none"):
                return Verdict("No single one of the changes is the cause, but without all of them the checks pass.",
                               self._sure(where, "now", "none"))
            return Verdict("The cause is that a page now starts only once it is shown: only with that undone as well the checks "
                           "pass.", self._sure(where, "now", "none", "late"))
        if self.gets_in("before"):
            return Verdict("The change matters, but none of the things this test can undo is the cause.",
                           self._sure(f"{where} It got in once more at the end.", "before", "none", "late"))
        return Verdict("The old program got in first and was refused at the end, so this test proves nothing.",
                       f"{where} The sites may have become stricter with every visit.")

    def _sure(self, where, *versions):
        mixed = any(True in said and False in said for said in map(self._later, versions))
        few = len(self.like(True, False)) == 1
        if mixed or few:
            return f"{where} Take it as a hint, not as proof: " + ("the answers differed between visits." if mixed else
                                                                 "it rests on one site.")
        return f"{where} Every later visit gave the same answer."


# --- how it is written down -----------------------------------------------------------------------


def summary(results):
    """For each version that ran: its title and how often it was let in, refused and anything else."""
    rows = []
    for version in VERSIONS.values():
        mine = [result for result in results if result.version == version.key]
        if mine:
            known = Counter(result.is_in for result in mine)
            rows.append((version.title, len(mine), known[True], known[False], known[None]))
    return rows


def rows(results):
    """One line of the table for each run."""
    return [(str(number), result.site, VERSIONS[result.version].title, str(result.ticks), str(result.pages), f"{result.seconds:.0f}",
             ", ".join(filter(None, (result.outcome, result.note)))) for number, result in enumerate(results, 1)]


HEADS = ("No.", "Site", "Program", "Ticks", "Pages", "Seconds", "Result")


def table(heads, lines):
    """`lines` under `heads`, as plain text."""
    lines = [tuple(map(str, line)) for line in lines]
    widths = [max(len(line[place]) for line in (heads, *lines)) for place in range(len(heads))]
    return "\n".join("  ".join(word.ljust(width) for word, width in zip(line, widths)).rstrip() for line in (heads, *lines))
