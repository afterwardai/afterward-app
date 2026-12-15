import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_guards as guards


class Guards(unittest.TestCase):
    def test_counts_code_but_not_comments_or_tests(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = pathlib.Path(tmp, "crates/a/src")
            src.mkdir(parents=True)
            (src / "lib.rs").write_text(
                "// remove_file is not called here\nfs::remove_file(p);\n#[cfg(test)]\nmod t { fn f() { fs::remove_dir_all(p); } }\n")
            self.assertEqual(guards.measure(pathlib.Path(tmp))["delete"], {"crates/a/src/lib.rs": 1})

    def test_a_new_place_or_one_more_call_fails(self):
        allowed = {"spawn": {"a.rs": 1}}
        self.assertEqual(guards.over({"spawn": {"a.rs": 1}}, allowed), [])
        self.assertEqual(guards.over({"spawn": {"a.rs": 2, "b.rs": 1}}, allowed),
                         [("spawn", "a.rs", 2, 1), ("spawn", "b.rs", 1, 0)])

    def test_update_only_lowers(self):
        allowed = {"spawn": {"a.rs": 3, "gone.rs": 1}}
        self.assertEqual(guards.lowered({"spawn": {"a.rs": 5, "new.rs": 1}}, allowed), {"spawn": {"a.rs": 3}})
        self.assertEqual(guards.lowered({"spawn": {"a.rs": 2}}, allowed), {"spawn": {"a.rs": 2}})


if __name__ == "__main__":
    unittest.main()
