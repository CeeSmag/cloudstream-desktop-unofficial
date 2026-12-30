"""What scripts/check_lab.py decides, without its window: which site meets which version next, what the helper's
log says of a check, and what the results mean. Pure, so that it is tested on every system."""

import re
from collections import Counter
from dataclasses import dataclass, field
from urllib.parse import urlsplit


@dataclass(frozen=True)
class Version:
    """One way to run a check. `lab` is what a lab helper is asked for (`CS_CHECK_LAB`) and what it calls that."""

    title: str
    helper: str
    lab: tuple | None = None


VERSIONS = {
    "fixed": Version("Fixed program", "now"),
    "quiet": Version("Fixed, but out of sight at first", "lab", ("quiet", "Quiet")),
    "no-dark": Version("Fixed, but without asking for dark", "lab", ("no-dark", "NoDark")),
}
TURNS = 2  # how often each site meets each version

ITSELF, TICKED, REFUSED, NO_TICK, STUCK = "by itself", "after a tick", "refused", "no tick", "no answer"
NO_CHECK, SKIPPED, BROKEN = "no check", "skipped", "did not work"
LET_IN, NOT_LET_IN = (ITSELF, TICKED), (REFUSED, NO_TICK, STUCK)


@dataclass
class Result:
    """How one site took one version."""

    site: str
    version: str
    outcome: str
    presses: int = 0
    pages: int = 0
    refused: int = 0
    seconds: float = 0.0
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
    (re.compile(r"(?<![\w:.])(?:[0-9a-f]{1,4}:){3,7}[0-9a-f:]*[0-9a-f](?![\w:])|(?<![\w:.])(?:[0-9a-f]{1,4}:){1,7}:[0-9a-f:]*", re.I), "[ip]"),
)


def clean(line):
    """`line` without anything that could let somebody in or tell who the viewer is. The helpers do not write such
    things; this is for the case that one does."""
    if line.startswith("passed\t"):
        return "\t".join(line.split("\t")[:3])
    for pattern, words in CLEANERS:
        line = pattern.sub(words, line)
    return line


PAGE = re.compile(r"check: answered: \d+ a challenge page\b.* page=(\d+)")
ANNOUNCED = re.compile(r"check lab: (\w+)")


@dataclass
class Course:
    """The course of one check, from the helper's lines."""

    pages: list = field(default_factory=list)
    presses: int = 0
    refused: int = 0
    is_pressed: bool = False
    is_shown: bool = False
    may_load_again: bool = False
    lab: str | None = None

    def hear(self, line):
        """Reads one line of the helper; True when something moved on."""
        if found := ANNOUNCED.search(line):
            self.lab = found[1]
        elif found := PAGE.search(line):
            return self._page(int(found[1]))
        elif "check: the viewer pressed in the page" in line:
            return self._press()
        elif line.startswith("stands-still\t"):
            self.may_load_again = line.rstrip().endswith("\t1")
        elif line.startswith("shown\t"):
            self.is_shown = True
            return True
        return False

    def _page(self, number):
        if number in self.pages:
            return False  # the browser asked for the same page twice, to say more of itself
        self.pages.append(number)
        self.refused += self.is_pressed
        self.is_pressed = self.may_load_again = False
        return True

    def _press(self):
        """One answer a page; what is pressed after it is none."""
        if not self.pages or self.is_pressed:
            return False
        self.is_pressed = True
        self.presses += 1
        return True

    def passed(self):
        """What a pass means."""
        return NO_CHECK if not self.pages else TICKED if self.presses else ITSELF

    def failed(self, reason):
        """What the helper's word that a check ended without a pass means: the outcome and a note."""
        if "does not accept" in reason:
            return REFUSED, ""
        if "could not confirm" in reason:
            return BROKEN, "blocked by the site"
        return BROKEN, clean(reason)

    def ran_out(self):
        """What it means that nothing more happened. Whether there was a box is known to the viewer alone."""
        if not self.pages:
            return BROKEN, "the site did not answer"
        if self.is_pressed:
            return STUCK, "nothing came after the tick"
        return NO_TICK, "no box came, or nobody ticked it"


# --- which run comes next --------------------------------------------------------------------------


@dataclass(frozen=True)
class Verdict:
    sentence: str
    more: str = ""


class Plan:
    """The runs of one test: every site twice in the fixed program and twice in the quiet one, and twice without
    dark pages only if the fixed one was not let in everywhere."""

    def __init__(self, sites):
        self.sites = list(sites)
        self.results = []
        self.queue = self._visits(("fixed", "quiet"))
        self.is_complete = False

    def _visits(self, versions):
        """Neither version is always first, nor always at the site the test has just come from."""
        return [(site, versions[(place + turn + half) % len(versions)])
                for turn in range(TURNS) for half in range(len(versions)) for place, site in enumerate(self.sites)]

    def next(self):
        """The site and the version of the next run; None at the end."""
        if not self.queue and not self.is_complete:
            self.is_complete = True
            if self._count("fixed")[False]:
                self.queue = self._visits(("no-dark",))
        return self.queue[0] if self.queue else None

    def add(self, result):
        self.queue.pop(0)
        self.results.append(result)

    def progress(self):
        """The number of the run under way and how many there are, as far as is known."""
        done = len(self.results)
        return min(done + 1, done + len(self.queue)), done + len(self.queue)

    def _count(self, version):
        return Counter(result.is_in for result in self.results if result.version == version)

    def _said(self, version):
        """How often `version` was let in, in words; empty when no visit told."""
        count = self._count(version)
        visits = count[True] + count[False]
        return f"{count[True]} of {visits} visit{'s' * (visits > 1)}" if visits else ""

    def verdict(self, is_stopped=False):
        if is_stopped and self.next():
            told = [f"{VERSIONS[key].title}: let in on {self._said(key)}" for key in VERSIONS if self._said(key)]
            return Verdict("The test was stopped before its end, so it has no answer yet.", f"So far: {'; '.join(told)}." if told else "")
        fixed, said = self._count("fixed"), self._said("fixed")
        if not said:
            return Verdict("No answer: no site asked the fixed program for a check, or none was finished.",
                           "Try again later, or with the VPN as it was when the checks were refused.")
        if not fixed[False]:
            return Verdict("The fixed program works: the sites let it in every time.", f"Let in on {said}. {self._quiet()}")
        sentence = ("The fixed program was let in on some visits and not on others, so something still bothers the sites." if fixed[True]
                    else "The sites still do not let the fixed program in.")
        return Verdict(sentence, f"Let in on {said}. {self._quiet()} {self._no_dark()}".strip())

    def _quiet(self):
        count, said = self._count("quiet"), self._said("quiet")
        if not said:
            return "Whether a page may start out of sight is not known."
        if not count[False]:
            return f"A page that starts out of sight was let in as well, on {said}."
        # Only where the fixed program is let in does a refusal come of the place.
        so = ("" if self._count("fixed")[False] else ", so starting on the card is the safer way" if count[True] else
              ", so a page has to start on the card")
        return f"A page that starts out of sight was let in on {said}{so}."

    def _no_dark(self):
        said = self._said("no-dark")
        return f"Without asking for dark pages: let in on {said}." if said else ""


# --- how it is written down -----------------------------------------------------------------------


def summary(results):
    """For each version that ran: its title and how often it was let in, refused and anything else."""
    lines = []
    for key, version in VERSIONS.items():
        mine = [result for result in results if result.version == key]
        if mine:
            known = Counter(result.is_in for result in mine)
            lines.append((version.title, len(mine), known[True], known[False], known[None]))
    return lines


def rows(results):
    """One line of the table for each run."""
    return [(str(number), result.site, VERSIONS[result.version].title, str(result.presses), str(result.pages), f"{result.seconds:.0f}",
             ", ".join(filter(None, (result.outcome, result.note)))) for number, result in enumerate(results, 1)]


HEADS = ("No.", "Site", "Program", "Ticks", "Pages", "Seconds", "Result")


def table(heads, lines):
    """`lines` under `heads`, as plain text."""
    lines = [tuple(map(str, line)) for line in lines]
    widths = [max(len(line[place]) for line in (heads, *lines)) for place in range(len(heads))]
    return "\n".join("  ".join(word.ljust(width) for word, width in zip(line, widths)).rstrip() for line in (heads, *lines))
