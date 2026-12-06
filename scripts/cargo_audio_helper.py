#!/usr/bin/env python3
"""Locate moss-audio-helper from Cargo JSON build messages."""

import json
import sys
from pathlib import Path


def is_moss_audio_package(package_id):
    return (
        "/moss-audio#" in package_id
        or "#moss-audio@" in package_id
        or package_id.startswith("moss-audio ")
    )


def extract_helper_candidates(lines):
    candidates = []
    for raw_line in lines:
        line = raw_line.strip()
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "build-script-executed":
            continue

        matched_env = False
        for pair in message.get("env", []):
            if isinstance(pair, list) and len(pair) == 2 and pair[0] == "MOSS_AUDIO_HELPER_PATH" and pair[1]:
                candidates.append(Path(pair[1]))
                matched_env = True

        if not matched_env and is_moss_audio_package(message.get("package_id", "")):
            out_dir = message.get("out_dir")
            if out_dir:
                candidates.append(Path(out_dir) / "moss-audio-helper")
    return candidates


def resolve_helper(lines):
    candidates = extract_helper_candidates(lines)
    if not candidates:
        raise FileNotFoundError("Cargo build messages did not report MOSS_AUDIO_HELPER_PATH for moss-audio.")
    for candidate in reversed(candidates):
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(f"Expected moss-audio-helper binary was not found at {candidates[-1]}.")


def main():
    if len(sys.argv) > 2:
        raise SystemExit("Usage: cargo_audio_helper.py [CARGO_JSON_FILE]")
    if len(sys.argv) == 2:
        with Path(sys.argv[1]).open(encoding="utf-8") as file:
            lines = file.readlines()
    else:
        lines = sys.stdin.readlines()
    try:
        print(resolve_helper(lines))
    except FileNotFoundError as err:
        raise SystemExit(str(err)) from err


if __name__ == "__main__":
    main()
