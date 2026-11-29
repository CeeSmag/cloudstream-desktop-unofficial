"""Fails when a tracked file or a commit message names a real plugin or plugin repository.

RULES.md ("No plugin or repository names"): real plugin names, repository owners, repository
names and their hosts stay out of git. The names to look for are themselves private, so they are
not in the repository either: they are read from `local_data/private_names.txt` (gitignored; one
term per line, `#` starts a comment; see docs/LOCAL_DATA.md). A term matches case-insensitively as
a whole word (letters and digits on either side end it).

    python scripts/check_private_names.py            # tracked files (what a commit would carry)
    python scripts/check_private_names.py --history  # also every commit message of every branch
    python scripts/check_private_names.py --names other.txt --repo <another checkout>
    python scripts/check_private_names.py --history --all-blobs  # also every file of every commit

Without the names file the check cannot run: it says so and exits 0 (CI and fresh clones have no
names to look for). Exit 1 when a name is found, with every file and line.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_NAMES = ROOT / "local_data" / "private_names.txt"


def read_terms(path: Path) -> list[str]:
    """The terms of a names file: no comments, no blank lines, no duplicates."""
    terms: list[str] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        term = line.strip()
        if term and not term.startswith("#") and term not in terms:
            terms.append(term)
    return terms


def pattern_for(terms: list[str]) -> re.Pattern[str] | None:
    """One case-insensitive whole-word pattern for all terms, longest first."""
    if not terms:
        return None
    alternatives = "|".join(re.escape(t) for t in sorted(terms, key=len, reverse=True))
    return re.compile(rf"(?<![A-Za-z0-9])(?:{alternatives})(?![A-Za-z0-9])", re.IGNORECASE)


def find_in_text(pattern: re.Pattern[str], text: str) -> list[tuple[int, str]]:
    """(line number, matched term) for every match."""
    found: list[tuple[int, str]] = []
    for number, line in enumerate(text.splitlines(), start=1):
        found.extend((number, match.group(0)) for match in pattern.finditer(line))
    return found


def git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=repo, capture_output=True, text=True, encoding="utf-8", check=True
    ).stdout


def tracked_files(repo: Path) -> list[str]:
    return [name for name in git(repo, "ls-files", "-z").split("\0") if name]


def check_files(pattern: re.Pattern[str], repo: Path = ROOT) -> list[str]:
    problems: list[str] = []
    for name in tracked_files(repo):
        if pattern.search(name):
            problems.append(f"{name}: the path names {pattern.search(name).group(0)!r}")
        path = repo / name
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue  # binary or missing (deleted in the working tree)
        problems.extend(f"{name}:{line}: {term!r}" for line, term in find_in_text(pattern, text))
    return problems


def check_history(pattern: re.Pattern[str], repo: Path = ROOT) -> list[str]:
    problems: list[str] = []
    log = git(repo, "log", "--all", "--format=%H%x00%B%x01")
    for entry in log.split("\x01"):
        commit, _, message = entry.strip().partition("\0")
        problems.extend(
            f"commit {commit[:10]} message line {line}: {term!r}"
            for line, term in find_in_text(pattern, message)
        )
    for ref in git(repo, "for-each-ref", "--format=%(refname:short)").splitlines():
        if pattern.search(ref):
            problems.append(f"ref {ref}: names {pattern.search(ref).group(0)!r}")
    return problems


def check_all_blobs(pattern: re.Pattern[str], repo: Path = ROOT) -> list[str]:
    """Every file of every commit of every ref (what a push of the history would carry)."""
    listing = git(repo, "rev-list", "--all", "--objects")
    paths: dict[str, str] = {}
    for line in listing.splitlines():
        oid, _, path = line.partition(" ")
        if path:
            paths.setdefault(oid, path)
    if not paths:
        return []
    batch = subprocess.run(
        ["git", "cat-file", "--batch"], cwd=repo, capture_output=True, check=True,
        input="".join(f"{oid}\n" for oid in paths).encode(),
    ).stdout
    problems: list[str] = []
    position = 0
    while position < len(batch):
        header_end = batch.index(b"\n", position)
        oid, kind, size = batch[position:header_end].decode().split(" ")
        start = header_end + 1
        content = batch[start:start + int(size)]
        position = start + int(size) + 1
        if pattern.search(paths[oid]):
            problems.append(f"history path {paths[oid]}: names {pattern.search(paths[oid]).group(0)!r}")
        if kind != "blob":
            continue
        try:
            text = content.decode("utf-8")
        except UnicodeDecodeError:
            continue
        found = find_in_text(pattern, text)
        if found:
            problems.append(f"history blob {oid[:10]} ({paths[oid]}): {sorted({t for _, t in found})!r}")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--names", type=Path, default=DEFAULT_NAMES)
    parser.add_argument("--history", action="store_true", help="also check commit messages and refs")
    parser.add_argument("--repo", type=Path, default=ROOT, help="the checkout to check (default: this one)")
    parser.add_argument("--all-blobs", action="store_true", help="also every file of every commit (slow)")
    args = parser.parse_args(argv)
    if not args.names.is_file():
        print(f"private names: {args.names} is not on this PC, nothing to check")
        return 0
    pattern = pattern_for(read_terms(args.names))
    if pattern is None:
        print("private names: the names file is empty, nothing to check")
        return 0
    problems = check_files(pattern, args.repo)
    if args.history:
        problems += check_history(pattern, args.repo)
    if args.all_blobs:
        problems += check_all_blobs(pattern, args.repo)
    for problem in problems:
        print(problem)
    if problems:
        print(f"private names: {len(problems)} mention(s) of a real plugin or repository (RULES.md)")
        return 1
    print("private names: no real plugin or repository is named")
    return 0


if __name__ == "__main__":
    sys.exit(main())
