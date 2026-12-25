"""Verify the release feed against the final disk image and embedded metadata."""
import pathlib
import plistlib
import sys
import xml.etree.ElementTree as ET

feed, image, url, plist = sys.argv[1:]
metadata = plistlib.loads(pathlib.Path(plist).read_bytes())
root = ET.parse(feed)
ns = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
identifiers = root.findall("./channel/" + ns + "bundleIdentifier")
if (metadata.get("SURequireFeedBundleIdentifier") is not True
        or len(identifiers) != 1 or not identifiers[0].text
        or identifiers[0].text != metadata["CFBundleIdentifier"]):
    sys.exit("Missing, ambiguous or unenforced update feed bundle identifier, or identifier mismatch")
items = root.findall("./channel/item")
if len(items) != 1:
    sys.exit("Expected exactly one update")
item = items[0]
archive = item.find("enclosure")
if (archive is None or archive.get("url") != url
        or archive.get("length") != str(pathlib.Path(image).stat().st_size)
        or not archive.get(ns + "edSignature")
        or item.findtext(ns + "version") != metadata["CFBundleVersion"]
        or item.findtext(ns + "shortVersionString") != metadata["CFBundleShortVersionString"]):
    sys.exit("Update feed does not match the packaged release")
print(archive.get(ns + "edSignature"))
