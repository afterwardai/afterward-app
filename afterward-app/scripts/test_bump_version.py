import pathlib
import shutil
import tempfile
import unittest

import bump_version as b

REAL = pathlib.Path(b.__file__).resolve().parent.parent


class Bump(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        (self.tmp / "src-tauri").mkdir()
        (self.tmp / "package.json").write_text('{\n  "name": "x",\n  "version": "1.2.3",\n  "dep": {"version": "9"}\n}\n')
        (self.tmp / "src-tauri" / "tauri.conf.json").write_text('{\n  "productName": "X",\n  "version": "1.2.3"\n}\n')
        (self.tmp / "Cargo.toml").write_text('[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2021"\nversion = "1.2.3"\n\n[dependencies]\nfoo = { version = "4" }\n')
        self.old = (b.ROOT, b.FILES)
        b.ROOT = self.tmp
        b.FILES = [self.tmp / "package.json", self.tmp / "src-tauri" / "tauri.conf.json", self.tmp / "Cargo.toml"]

    def tearDown(self):
        b.ROOT, b.FILES = self.old
        shutil.rmtree(self.tmp)

    def test_each_level(self):
        self.assertEqual(b.next_version("1.2.3", "patch"), "1.2.4")
        self.assertEqual(b.next_version("1.2.3", "minor"), "1.3.0")
        self.assertEqual(b.next_version("1.2.3", "major"), "2.0.0")

    def test_writes_only_the_app_version_in_all_three_files(self):
        b.write_version("1.3.0")
        self.assertEqual(set(b.read_versions().values()), {"1.3.0"})
        self.assertIn('"dep": {"version": "9"}', (self.tmp / "package.json").read_text())
        self.assertIn('foo = { version = "4" }', (self.tmp / "Cargo.toml").read_text())

    def test_dry_run_changes_nothing(self):
        b.main(["x", "minor", "--dry-run"])
        self.assertEqual(set(b.read_versions().values()), {"1.2.3"})

    def test_double_dash_level_is_accepted(self):
        b.main(["x", "--patch"])
        self.assertEqual(set(b.read_versions().values()), {"1.2.4"})

    def test_check_fails_on_a_mismatch(self):
        b.main(["x", "--check", "1.2.3"])
        with self.assertRaises(SystemExit):
            b.main(["x", "--check", "1.2.4"])

    def test_files_that_disagree_are_refused(self):
        (self.tmp / "package.json").write_text('{"version": "1.0.0"}')
        with self.assertRaises(SystemExit):
            b.main(["x", "patch"])

    def test_the_real_files_agree(self):
        old = b.ROOT, b.FILES
        b.ROOT, b.FILES = REAL, [REAL / "package.json", REAL / "src-tauri" / "tauri.conf.json", REAL / "Cargo.toml"]
        try:
            self.assertEqual(len(set(b.read_versions().values())), 1)
        finally:
            b.ROOT, b.FILES = old


if __name__ == "__main__":
    unittest.main()
