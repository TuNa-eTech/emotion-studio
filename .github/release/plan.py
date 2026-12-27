"""Validate tags before building. Stamp only the runner's disposable checkout."""
import json
import os
import re
import sys
from pathlib import Path

RUNNERS = {
    "macos-arm64": "macos-15",
    "macos-x64": "macos-15-intel",
    "linux-x64": "ubuntu-24.04",
    "windows-x64": "windows-2025",
}
SEMVER = r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}"


def stamp(version):
    if len(version) > 40 or not re.fullmatch(SEMVER, version):
        raise ValueError("Expected a stable x.y.z version")
    manifest = Path("Cargo.toml")
    lock = Path("Cargo.lock")
    contents, count = re.subn(r'(\[workspace\.package\]\s+version = ")[^"]+',
                              rf"\g<1>{version}", manifest.read_text(encoding="utf8"))
    if count != 1:
        raise ValueError("Workspace version missing")
    packages = re.sub(r'(name = "(?:emotion-[\w-]+|xtask)"\nversion = ")[^"]+("(?=\ndependencies))',
                      rf'\g<1>{version}"', lock.read_text(encoding="utf8"))
    manifest.write_text(contents, encoding="utf8")
    lock.write_text(packages, encoding="utf8")


def plan():
    target = os.environ.get("TARGET", "all")
    if target in ("intel-v0.1.0", "warm"):
        if (os.environ.get("GITHUB_EVENT_NAME"), os.environ.get("GITHUB_REF")) != ("workflow_dispatch", "refs/heads/main"):
            raise ValueError("Run this operation manually on main")
        if target == "intel-v0.1.0":
            target = "macos-x64"
    platforms = [{"platform": p, "os": runner} for p, runner in RUNNERS.items()
                 if target in ("all", "native", "warm", p)]
    version = re.search(r'\[workspace\.package\]\s+version = "([^"]+)"',
                        Path("Cargo.toml").read_text())[1]
    if os.environ["GITHUB_REF_TYPE"] == "tag":
        tag = os.environ["GITHUB_REF_NAME"]
        if not re.fullmatch("v" + SEMVER, tag):
            raise ValueError("Release tags must be vX.Y.Z")
        version = tag[1:]
    if not platforms or len(version) > 40 or not re.fullmatch(SEMVER, version):
        raise ValueError("Invalid version or platform")
    with open(os.environ["GITHUB_OUTPUT"], "a") as out:
        print("matrix=" + json.dumps({"include": platforms}), file=out)
        print("version=" + version, file=out)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--stamp":
        stamp(sys.argv[2])
    else:
        plan()
