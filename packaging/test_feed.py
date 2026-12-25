"""Regression checks for the release feed identity gate."""
import pathlib
import plistlib
import subprocess
import sys
import tempfile
import unittest


class FeedIdentity(unittest.TestCase):
    def verify(self, identifiers, required=True):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            image = root / "Dispatch.dmg"
            image.write_bytes(b"x")
            plist = root / "Info.plist"
            plist.write_bytes(plistlib.dumps(dict(
                CFBundleIdentifier="com.legacycode.dispatch",
                CFBundleVersion="3", CFBundleShortVersionString="0.1.0",
                SURequireFeedBundleIdentifier=required)))
            feed = root / "appcast.xml"
            ids = "".join(f"<s:bundleIdentifier>{i}</s:bundleIdentifier>" for i in identifiers)
            feed.write_text(f"""<rss xmlns:s="http://www.andymatuschak.org/xml-namespaces/sparkle">
                <channel>{ids}<item><s:version>3</s:version>
                <s:shortVersionString>0.1.0</s:shortVersionString>
                <enclosure url="https://example.org/app" length="1" s:edSignature="fixture"/>
                </item></channel></rss>""")
            return subprocess.run([
                sys.executable, pathlib.Path(__file__).with_name("verify.py"),
                feed, image, "https://example.org/app", plist,
            ], capture_output=True, text=True)

    def test_identity(self):
        app = "com.legacycode.dispatch"
        self.assertEqual(self.verify([app]).returncode, 0)
        for ids, required in [([], True), ([app + ".dev"], True),
                              ([app, app], True), ([app], False)]:
            with self.subTest(ids=ids, required=required):
                result = self.verify(ids, required)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("bundle identifier", result.stderr)


if __name__ == "__main__":
    unittest.main()
