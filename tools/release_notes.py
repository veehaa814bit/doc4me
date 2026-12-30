#!/usr/bin/env python3

"""Write GitHub release notes from the section for the released code.

Doc4Me names releases by the commit they were built from: a release's section is headed
`## [<commit>] - YYYY-MM-DD` (short commit). Sections released before that change keep their
version headings (`## [1.1.4] - ...`). The notes contain only the section for this release;
previous releases are not repeated.

A release published by version number (`--version`) also takes the section headed with that version,
`## [1.2.6-rc.4] - 2026-12-30`, when none names its commit.

A Release made by the Release workflow (`.github/workflows/release.yml`) from a commit whose
CHANGELOG has no section for it yet uses `--unreleased-as "<title>"`: non-empty `[Unreleased]`
entries stand as that release's section, headed `## [<title>] - <date>`. By default an empty
section stops the release; `--allow-missing` instead skips the notes so publishing can continue.

Usage: release_notes.py <commit> <output> --repo owner/name --commit <full sha>
                        [--unreleased-as "<title>" [--date YYYY-MM-DD]]
"""

from __future__ import annotations

import argparse
import datetime
import re
from pathlib import Path

LIMIT = 125_000
WIDTHS = (160, 120, 100, 80, 60)
SECTION = re.compile(r"^## \[([^\]]+)\](?: - .*)?$", re.MULTILINE)
COMMIT = re.compile(r"[0-9a-f]{7,40}")
TITLE = re.compile(r"[0-9A-Za-z][0-9A-Za-z .()·-]{0,79}")


def sections(changelog: str) -> list[tuple[str, str]]:
    """Every released section as (heading id, body), in file order (newest first)."""
    matches = list(SECTION.finditer(changelog))
    result = []
    for index, match in enumerate(matches):
        if match.group(1).lower() == "unreleased":
            continue
        end = matches[index + 1].start() if index + 1 < len(matches) else len(changelog)
        body = changelog[match.start() : end]
        body = "\n".join(line for line in body.splitlines() if not re.match(r"\[[^\]]+\]: ", line)).strip()
        result.append((match.group(1), body))
    return result


def unreleased(changelog: str) -> str:
    """The body of the `[Unreleased]` section without its heading (empty when there is none)."""
    found = list(SECTION.finditer(changelog))
    for index, match in enumerate(found):
        if match.group(1).lower() == "unreleased":
            end = found[index + 1].start() if index + 1 < len(found) else len(changelog)
            body = changelog[match.end() : end]
            return "\n".join(line for line in body.splitlines() if not re.match(r"\[[^\]]+\]: ", line)).strip()
    return ""


def has_content(body: str) -> bool:
    return any(line.strip() and not line.lstrip().startswith("#") for line in body.splitlines())


def matches(heading: str, commit: str) -> bool:
    """A heading names this release when one commit is a prefix of the other (short or full)."""
    heading = heading.lower()
    return bool(COMMIT.fullmatch(heading)) and (heading.startswith(commit) or commit.startswith(heading))


def compact(heading: str, body: str, detail_url: str, width: int = 160) -> str:
    """Keep all release headings and top-level entry summaries (their first `width` characters)
    when notes need shortening."""
    lines = body.splitlines()
    header = next((line for line in lines if line.startswith("## ")), f"## [{heading}]")
    kept = [f"{header} · [Full release notes]({detail_url})", ""]
    for line in lines[1:]:
        if line.startswith("### ") or (line.startswith("- ") and not line.startswith("-  ")):
            kept.append(line[:width])
    return "\n".join(kept).rstrip()


def has_readme_highlights(readme: str, version: str) -> bool:
    heading = f"## ไฮไลต์ v{version}"
    headings = list(re.finditer(r"^## .+$", readme, re.MULTILINE))
    sections = []
    for index, match in enumerate(headings):
        if match.group(0) != heading:
            continue
        end = headings[index + 1].start() if index + 1 < len(headings) else len(readme)
        sections.append(readme[match.end() : end])
    return len(sections) == 1 and bool(re.search(r"^- .+", sections[0], re.MULTILINE))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("release", help="the release's commit (short or full), as in its CHANGELOG heading")
    parser.add_argument("output", type=Path)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--server", default="https://github.com")
    parser.add_argument("--commit", required=True, help="full commit SHA the CHANGELOG links point at")
    parser.add_argument("--changelog", type=Path, default=Path("CHANGELOG.md"))
    parser.add_argument("--version", help="released version; requires a matching README highlights section")
    parser.add_argument("--readme", type=Path, default=Path("README.md"))
    parser.add_argument("--unreleased-as", help="title for the [Unreleased] entries when no section names this commit")
    parser.add_argument("--allow-missing", action="store_true", help="skip output when release notes are missing")
    parser.add_argument("--date", help="date for --unreleased-as (YYYY-MM-DD, default today in UTC)")
    args = parser.parse_args()

    release = args.release.lower()
    if not COMMIT.fullmatch(release):
        parser.error("release must be a commit SHA (7 to 40 hex digits)")
    if not COMMIT.fullmatch(args.commit.lower()):
        parser.error("--commit must be a commit SHA")
    try:
        text = args.changelog.read_text(encoding="utf-8")
    except FileNotFoundError:
        if args.unreleased_as is None and not args.allow_missing:
            parser.error(f"changelog not found: {args.changelog}")
        text = ""
    found = sections(text)
    synthetic = None  # the --unreleased-as title, whose entries sit under [Unreleased] in the file
    start = next((i for i, (heading, _) in enumerate(found) if matches(heading, release)), None)
    if start is None and args.version:
        start = next((i for i, (heading, _) in enumerate(found) if heading.removeprefix("v") == args.version), None)
    if start is not None:
        found = [found[start]]
        if args.allow_missing and not has_content(found[0][1]):
            print("::notice::No release notes found; publishing without notes.")
            return
    elif args.unreleased_as is not None:
        title = args.unreleased_as.strip()
        if not TITLE.fullmatch(title):
            parser.error("--unreleased-as must be letters, digits, spaces and . - · ( ) only")
        date = args.date or datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", date):
            parser.error("--date must be YYYY-MM-DD")
        body = unreleased(text)
        if not body or (args.allow_missing and not has_content(body)):
            if args.allow_missing:
                print("::notice::No release notes found; publishing without notes.")
                return
            parser.error("the [Unreleased] section is empty; add verified notes for this release")
        found = [(title, f"## [{title}] - {date}\n\n{body}")]
        synthetic = title
    else:
        if args.allow_missing:
            print("::notice::No release notes found; publishing without notes.")
            return
        parser.error(f"CHANGELOG.md has no section headed [{release}]")

    if args.version is not None:
        try:
            readme = args.readme.read_text(encoding="utf-8")
        except FileNotFoundError:
            parser.error(f"README not found: {args.readme}")
        if not has_readme_highlights(readme, args.version):
            parser.error(f"README must contain one non-empty '## ไฮไลต์ v{args.version}' section")

    full = "\n\n---\n\n".join(body for _, body in found)
    if len(full.encode("utf-8")) <= LIMIT:
        result = full
    else:
        # Summaries cut shorter and shorter until every release still fits with its link.
        for width in WIDTHS:
            result = "\n\n---\n\n".join(
                compact(
                    heading,
                    body,
                    f"{args.server}/{args.repo}/blob/{args.commit}/docs/RELEASE_NOTES.md#"
                    f"{'unreleased' if heading == synthetic else anchor(body)}",
                    width,
                )
                for heading, body in found
            )
            if len(result.encode("utf-8")) <= LIMIT:
                break
        else:
            raise SystemExit("cumulative release summaries exceed GitHub's 125,000-byte limit")
    args.output.write_text(result.rstrip() + "\n", encoding="utf-8")


def anchor(body: str) -> str:
    header = next((line[3:] for line in body.splitlines() if line.startswith("## ")), "")
    return re.sub(r"[^\w -]", "", header.lower()).strip().replace(" ", "-")


if __name__ == "__main__":
    main()
