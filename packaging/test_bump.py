import tempfile
import unittest
from pathlib import Path

from bump import bump


class VersionTest(unittest.TestCase):
    def test_release_sequence(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / "rust"
            readme = root.parent / "README.md"
            readme.write_text("releases/download/v0.9.8/Dispatch-0.9.8.dmg")
            (root / "app/src").mkdir(parents=True)
            manifest = root / "app/Cargo.toml"
            lock = root / "Cargo.lock"
            source = root / "app/src/version.rs"
            manifest.write_text('[package]\nname = "dispatch"\nversion = "0.9.9"\n')
            lock.write_text('[[package]]\nname = "dispatch"\nversion = "0.9.9"\n')
            source.write_text("pub const BUILD: u32 = 41;\n")
            self.assertEqual(bump(root, "0.10.0"), 42)
            self.assertEqual(bump(root, "1.0.0"), 43)
            self.assertEqual(readme.read_text(), "releases/download/v1.0.0/Dispatch-1.0.0.dmg")
            for path in manifest, lock:
                self.assertIn('version = "1.0.0"', path.read_text())
            for v in ("1.0.0", "0.99.0", "1.0", "01.2.3", "v2.0.0", "1.2.3-rc1"):
                with self.assertRaises(ValueError):
                    bump(root, v)
            lock.write_text("")
            with self.assertRaises(ValueError):
                bump(root, "2.0.0")
            self.assertIn('version = "1.0.0"', manifest.read_text())
            self.assertEqual(source.read_text(), "pub const BUILD: u32 = 43;\n")
