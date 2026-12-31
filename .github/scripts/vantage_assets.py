"""Package final (post-signing) binaries without breaking legacy download URLs."""
import os
from pathlib import Path
import re
import shutil


def package(dist, build, version_source):
    if not re.fullmatch(r"[bn][1-9][0-9]*", build):
        raise ValueError("Invalid Vantage build ID")
    match = re.search(r'^pub const ID: &str = "([a-zA-Z0-9._-]+)";', version_source, re.M)
    if not match:
        raise ValueError("Missing Minecraft version")
    base = f"vantage-{match[1]}-{build}"
    for target in (
        "X64-Windows.exe", "X64-v3-Windows.exe", "ARM64-Windows.exe",
        "X64-Linux", "X64-v3-Linux", "ARM64-Linux", "ARM64-macOS", "aarch64-android",
    ):
        suffix = ".exe" if target == "X64-Windows.exe" else f"-{target}"
        shutil.copy2(dist / f"pumpkin-{target}", dist / (base + suffix))
    return base


if __name__ == "__main__":
    source = Path("crates/pumpkin-data/src/generated/game_version.rs").read_text(encoding="utf8")
    name = package(Path("dist"), os.environ["VANTAGE_BUILD"], source)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
        print(f"name={name}", file=output)
