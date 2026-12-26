"""Run python3 packaging/bump.py 0.1.2 before committing a new release."""
import argparse
import re
from pathlib import Path


def components(value):
    parts = value.split(".")
    if len(parts) != 3 or any(not re.fullmatch(r"0|[1-9][0-9]*", p) for p in parts):
        raise ValueError("Expected a version like 0.1.2")
    return tuple(map(int, parts))


def download(version):
    return f"releases/download/v{version}/Dispatch-{version}.dmg"


def bump(root, version):
    readme = root.parent / "README.md"
    manifest = root / "app/Cargo.toml"
    lock = root / "Cargo.lock"
    source = root / "app/src/version.rs"
    original = {p: p.read_text() for p in (manifest, lock, source, readme)}
    package = 'name = "dispatch"\nversion = "'
    current, = re.findall(re.escape(package) + r'([^"]+)"', original[manifest])
    if components(version) <= components(current):
        raise ValueError(f"Version must be newer than {current}")
    old = package + current + '"'
    if original[lock].count(old) != 1:
        raise ValueError("Cargo.lock does not match the app version")
    prefix = "pub const BUILD: u32 = "
    number, = re.findall("^" + prefix + r"([0-9]+);$", original[source], re.M)
    build = int(number) + 1
    if build >= 2**32:
        raise ValueError("Build number exceeds u32")
    updated = {p: original[p].replace(old, package + version + '"') for p in (manifest, lock)}
    updated[source] = original[source].replace(prefix + number + ";", f"{prefix}{build};")
    # A failed release can leave the last published download one version behind.
    published, = re.findall(r"releases/download/v([0-9.]+)/Dispatch-\1\.dmg", original[readme])
    if components(published) > components(current):
        raise ValueError("README download link does not match the current release")
    updated[readme] = original[readme].replace(download(published), download(version))
    written = []
    try:
        for path, text in updated.items():
            path.write_text(text)
            written.append(path)
    except OSError:
        for path in written:
            path.write_text(original[path])
        raise
    return build


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    args = parser.parse_args()
    try:
        number = bump(Path(__file__).resolve().parents[1] / "rust", args.version)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(f"Dispatch {args.version} (build {number})")
