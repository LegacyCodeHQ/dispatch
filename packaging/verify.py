"""Verify the release feed against the final disk image and embedded metadata."""
import pathlib
import plistlib
import sys
import xml.etree.ElementTree as ET

feed, image, url, plist = sys.argv[1:]
metadata = plistlib.loads(pathlib.Path(plist).read_bytes())
items = ET.parse(feed).findall("./channel/item")
if len(items) != 1:
    sys.exit("Expected exactly one update")
item = items[0]
ns = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
archive = item.find("enclosure")
if (archive is None or archive.get("url") != url
        or archive.get("length") != str(pathlib.Path(image).stat().st_size)
        or not archive.get(ns + "edSignature")
        or item.findtext(ns + "version") != metadata["CFBundleVersion"]
        or item.findtext(ns + "shortVersionString") != metadata["CFBundleShortVersionString"]):
    sys.exit("Update feed does not match the packaged release")
print(archive.get(ns + "edSignature"))
