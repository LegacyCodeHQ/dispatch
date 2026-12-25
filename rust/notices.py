"""Reproduce the Mac dependency and asset notices from Cargo's locked sources."""
import argparse
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
OUTPUT = ROOT.parent / "THIRD_PARTY_LICENSES.md"


def inventory():
    packages = {}
    for arch in ("aarch64", "x86_64"):
        raw = subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1",
             "--filter-platform", arch + "-apple-darwin", "--features", "dispatch/production"],
            cwd=ROOT,
        )
        for pkg in json.loads(raw)["packages"]:
            if pkg["source"]:
                packages[pkg["id"]] = pkg
    return sorted(packages.values(), key=lambda p: (p["name"], p["version"]))


def generate():
    packages = inventory()
    rune = next(p for p in packages if p["name"] == "rune")
    checkout = Path(rune["manifest_path"]).parents[2]
    revision = rune["source"].split("#")[-1]
    lines = [
        "# Third-party licenses", "",
        "This inventory covers the locked macOS Cargo workspace, including build",
        "dependencies, and the bundled artwork and fonts. Upstream projects may",
        "include notices for optional features. For dual-licensed crates with",
        "an MIT option we use that option.", "",
        f"[Rune source](https://github.com/anomalyco/rune/tree/{revision})", "",
        "Package | Version | Declared license", "--- | --- | ---",
    ]
    texts = {}

    def add(name, text):
        normalized = "\n".join(line.rstrip() for line in text.strip().splitlines())
        texts.setdefault(normalized, []).append(name)

    for pkg in packages:
        name, version, license_id = pkg["name"], pkg["version"], pkg["license"]
        if not license_id:
            raise ValueError(f"Missing license for {name}")
        lines.append(f"{name} | {version} | {license_id}")
        if pkg["source"] == rune["source"]:
            if license_id not in ("MIT", "MIT AND BSD-3-Clause", "MIT AND OFL-1.1"):
                raise ValueError(f"Review Rune license for {name}")
            continue
        path = Path(pkg["manifest_path"]).parent
        if name in {"block2", "objc2", "objc2-encode"} and license_id == "MIT":
            # The published crates omit LICENSE.md. The upstream repository
            # declares MIT. Include its attribution and the standard MIT terms.
            mit = (checkout / "LICENSE").read_text().split("Permission is hereby granted", 1)[1]
            add(name, "MIT License\n\nCopyright (c) Mads Marquart and contributors\n"
                "https://github.com/madsmtm/objc2\n\nPermission is hereby granted" + mit)
            continue
        if license_id != "Zlib" and ("MIT" not in license_id.split(" OR ") or " AND " in license_id):
            raise ValueError(f"Review license for {name}")
        files = ["LICENSE-MIT", "LICENSE-MIT.md", "LICENSE.txt", "LICENSE.md", "LICENSE"]
        notice = next((path / f for f in files if (path / f).is_file()), None)
        if not notice:
            raise ValueError(f"Supply attribution for {name}")
        add(f"{name} {version}", notice.read_text())

    for file in ["LICENSE", "THIRD_PARTY_NOTICES.md", "crates/rune-svg/LICENSE-BSD-3-CLAUSE",
                 "crates/rune-text-fonts/assets/IBMPlexMono-LICENSE.txt",
                 "crates/rune-text-fonts/assets/Inter-LICENSE.txt",
                 "crates/rune-kit-core/assets/math/FONT_NOTICE.txt",
                 "crates/rune-kit-core/assets/math/OFL.txt",
                 "crates/rune-a11y/THIRD_PARTY_NOTICES.md"]:
        add("Rune / " + file, (checkout / file).read_text())
    for file in sorted((ROOT / "app/assets").glob("*/*.txt")):
        add(str(file.relative_to(ROOT)), file.read_text())
    for text, names in texts.items():
        lines.extend(["", "## " + ", ".join(names), "", "````text", text, "````"])
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    result = generate()
    if parser.parse_args().write:
        OUTPUT.write_text(result)
    elif not OUTPUT.is_file() or OUTPUT.read_text() != result:
        raise SystemExit("Stale notices. Run python3 rust/notices.py --write and review the diff.")
