"""Replay the hover examples against a Dispatch executable at 2x."""
import json
import subprocess
import sys
from pathlib import Path

binary = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
cases = [
    ("branch-long-path", "440x352", "text", "~/code/team/projects/desktop/tools/notebook"),
    ("names-repos", "408x214", "text", "customer-notifications-service-ios"),
    ("names-branches", "408x214", "text", "feature/notifications/retry-failed-deliveries"),
    ("names-routes", "408x312", "text", "origin/feature/notifications/retry-failed-reminders"),
    ("inbox-storage-details", "440x631", "text", "feature/search"),
    ("remote-pull-failed-details", "401x370", "label", "Pull failed"),
    ("remote-push-failed-details", "401x370", "label", "Push failed"),
    ("remote-missing-failed-details", "401x337", "label", "Recreation failed"),
]


def capture(scene, size, target, *args):
    tree = target.with_suffix(".json")
    command = [binary, "--scene", "s-" + scene, "--size", size, "--theme", "dark",
                    "--tree", tree, "--scale", "2", "--font-smoothing", "off", *args]
    result = subprocess.run(command, stderr=subprocess.PIPE, text=True)
    if result.returncode:
        sys.exit(f"{scene} replay failed {result.stderr}")
    return json.loads(tree.read_text())


for scene, size, field, title in cases:
    target = out / scene
    initial = capture(scene, size, target)
    row, = [e for e in initial["elements"] if e.get(field) == title]
    if field == "label" and not row.get("disabled"):
        sys.exit(f"{scene} expected disabled action")
    x, y, w, h = row["rect"]
    if scene == "branch-long-path":
        labels = {e.get("text"): e["rect"] for e in initial["elements"]}
        nx, ny, nw, _ = labels["notebook"]
        dot, _, dw, _ = labels["·"]
        change, cy, _, _ = labels["Change…"]
        if not (ny == y == cy and nx + nw + 8 <= dot and dot + dw + 8 <= x
                and x + w + 12 <= change and w > 0):
            sys.exit(f"{scene} path overlaps name, separator or Change action")
    events = [{"t": 0.02, "type": "move", "x": x+w/2, "y": y+h/2}]
    script = target.with_suffix(".input.json")
    script.write_text(json.dumps({"events": events}))
    result = capture(scene, size, target, "--script", script, "--at", "1.2",
                     "--snap", target.with_suffix(".png"))
    expected = title if scene != "inbox-storage-details" else "Track and Ignore are unavailable because Dispatch can’t save changes."
    tip = result.get("tooltip") or {}
    if tip.get("text") != expected:
        sys.exit(f"{scene} expected {expected!r}, got {tip!r}")
    left, top, width, height = tip["rect"]
    vw, vh = result["viewport"]
    if not (0 <= left < left+width <= vw and 0 <= top < top+height <= vh):
        sys.exit(f"{scene} tooltip outside viewport {tip}")
    print(scene, expected)
