"""Finder layout for the 620 x 360 install artwork. No Finder automation on CI."""
import sys
from pathlib import Path

from dmgbuild import build_dmg
from ds_store import DSStore

APP = "Emotion Studio.app"
LOCATIONS = {APP: (150, 170), "Applications": (470, 170)}


def build(output, background):
    build_dmg(output, "Emotion Studio", settings={
        "format": "UDZO",
        "files": [f"dist/{APP}"],
        "symlinks": {"Applications": "/Applications"},
        "icon": "crates/app/assets/brand/EmotionStudio.icns",
        "background": background,
        "window_rect": ((150, 150), (620, 360)),
        "icon_locations": LOCATIONS,
        "icon_size": 100,
        "text_size": 14,
    })


def check(root):
    assert {p.name for p in root.iterdir() if not p.name.startswith(".")} == LOCATIONS.keys()
    assert (root / APP).is_dir() and not (root / APP).is_symlink()
    assert (root / "Applications").readlink() == Path("/Applications")
    assert (root / ".background.tiff").stat().st_size > 0
    with DSStore.open(str(root / ".DS_Store"), "r") as store:
        view = store["."]["icvp"]
        assert view["backgroundType"] == 2 and view["backgroundImageAlias"]
        assert view["iconSize"] == 100
        assert store["."]["bwsp"]["ShowToolbar"] is False
        for name, position in LOCATIONS.items():
            assert store[name]["Iloc"] == position


if __name__ == "__main__":
    if sys.argv[1] == "--check":
        check(Path(sys.argv[2]))
    else:
        build(*sys.argv[1:])
