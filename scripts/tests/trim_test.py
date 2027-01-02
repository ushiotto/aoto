#!/usr/bin/env python3
"""scripts/trim-target.py のテスト。作ったフォルダの中だけで動かす (`scripts/check.sh ci` が呼ぶ)。"""
import fcntl
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MERGED = 1_700_000_000
BEFORE, AFTER = MERGED - 60, MERGED + 60


class Trim(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory()
        self.addCleanup(made.cleanup)
        self.home = Path(made.name).resolve() / "checkout"
        self.outside = Path(made.name).resolve() / "outside"
        (self.home / "scripts").mkdir(parents=True)
        (self.home / "crates/aoto-core").mkdir(parents=True)
        shutil.copy(ROOT / "scripts/trim-target.py", self.home / "scripts")
        self.git("init", "-q")
        self.main(MERGED)

    def git(self, *told, at=MERGED):
        who = {f"GIT_{role}_{what}": "a@example.com" for role in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}
        env = {**os.environ, **who, "GIT_COMMITTER_DATE": f"{at} +0000", "GIT_AUTHOR_DATE": f"{at} +0000"}
        return subprocess.run(["git", "-C", self.home, *told], env=env, check=True, capture_output=True, text=True).stdout.strip()

    def main(self, at):
        self.git("commit", "-q", "--allow-empty", "--no-verify", "-m", "main", at=at)
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def build(self, path, *times, under=None):
        """ファイルを持つフォルダ。times は、1 つずつの時刻。"""
        folder = (under or self.home / "target") / path
        for number, at in enumerate(times):
            file = folder / "out" / f"{number}.rlib"
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(b"x" * 9_000)
            os.utime(file, (at, at))
        return folder

    def trim(self, *told):
        env = {key: value for key, value in os.environ.items() if key != "CARGO_TARGET_DIR"}
        return subprocess.run([sys.executable, self.home / "scripts/trim-target.py", *told], env=env, cwd="/", capture_output=True, text=True, check=False)

    def removed(self, *folders):
        answer = self.trim("--remove")
        self.assertEqual(answer.returncode, 0, answer.stderr)
        return [own.exists() for own in folders]

    def test_it_says_what_goes_and_removes_only_when_asked(self):
        old = [self.build("debug/build/aoto-core/a", BEFORE), self.build("fast/incremental/core-1", BEFORE)]
        for told in ((), ("--help",)):
            answer = self.trim(*told)
            self.assertTrue(all(own.exists() for own in old), told)
        self.assertEqual(self.trim("--help").returncode, 1)
        said = self.trim()
        self.assertEqual(said.returncode, 0, said.stderr)
        for part in ("target/debug: 1 個", "target/fast: 1 個", "合わせて 2 個", "--remove"):
            self.assertIn(part, said.stdout)
        answer = self.trim("--remove")
        self.assertLess(answer.stdout.index("合わせて 2 個"), answer.stdout.index("消しました"))
        self.assertFalse(any(own.exists() for own in old))

    def test_only_old_builds_of_our_own_crates_go(self):
        gone = [
            self.build("debug/build/aoto-core/old", BEFORE, BEFORE - 9_999),
            self.build("shard/build/aoto-desktop/old", BEFORE),
            self.build("release/incremental/old", BEFORE),
        ]
        kept = [
            self.build("debug/build/aoto-core/new", AFTER),
            self.build("debug/build/aoto-core/partly", BEFORE, AFTER),
            self.build("debug/build/serde/old", BEFORE),
            self.build("debug/examples", BEFORE),
            self.build("debug/incremental/new", AFTER),
            self.build("notes/build/aoto-core/old", BEFORE),
            self.build("compare/target/debug/build/aoto-core/old", BEFORE),
        ]
        self.assertEqual(self.removed(*gone), [False] * len(gone))
        self.assertEqual([own.exists() for own in kept], [True] * len(kept))

    def test_a_main_that_is_not_merged_yet_does_not_count(self):
        here = self.git("rev-parse", "HEAD")
        self.main(MERGED + 9_999)
        self.git("reset", "-q", "--hard", here)
        mine = self.build("debug/build/aoto-core/mine", AFTER)
        self.assertEqual(self.removed(mine), [True])
        self.git("merge", "-q", "--ff-only", "origin/main")
        self.assertEqual(self.removed(mine), [False])

    def test_no_link_is_followed(self):
        kept = self.build("aoto-core/old", BEFORE, under=self.outside)
        build = self.home / "target/debug/build"
        for link, to in (
            (self.home / "target", self.outside.parent / "whole"),
            (self.home / "target/debug", self.outside.parent / "profile"),
            (build, self.outside),
            (build / "aoto-core", self.outside / "aoto-core"),
            (build / "aoto-core/old", kept),
            (self.home / "target/debug/incremental", self.outside / "aoto-core"),
        ):
            shutil.rmtree(self.home / "target", ignore_errors=True)
            whole = self.build("debug/build/aoto-core/old", BEFORE, under=self.outside.parent / "whole")
            profile = self.build("build/aoto-core/old", BEFORE, under=self.outside.parent / "profile")
            link.parent.mkdir(parents=True, exist_ok=True)
            link.symlink_to(to)
            answer = self.trim("--remove")
            # target/ そのものがリンクなら断り、中のリンクは、ないものとする。
            self.assertEqual(answer.returncode, int(link.name == "target"), answer.stderr)
            self.assertTrue(kept.exists() and whole.exists() and profile.exists() and link.is_symlink(), link)
            link.unlink()

    def test_one_that_cannot_be_removed_is_named_and_the_rest_goes(self):
        stuck = self.build("debug/build/aoto-core/b", BEFORE)
        print_of_it = self.build("fingerprint", BEFORE, under=stuck)
        rest = [self.build(f"debug/build/aoto-core/{name}", BEFORE) for name in "ac"]
        (stuck / "out").chmod(0o500)
        self.addCleanup((stuck / "out").chmod, 0o700)
        answer = self.trim("--remove")
        self.assertEqual(answer.returncode, 1, answer.stdout)
        self.assertIn("1 個は消せませんでした", answer.stderr)
        self.assertIn("target/debug/build/aoto-core/b: ", answer.stderr)
        self.assertEqual([own.exists() for own in [*rest, stuck / "out", print_of_it]], [False, False, True, False])

    def refused(self, folder):
        answer = self.trim("--remove")
        self.assertEqual((answer.returncode, folder.exists()), (1, True), answer.stdout)
        self.assertIn("動いている", answer.stderr)

    def test_nothing_goes_while_cargo_holds_its_lock(self):
        old = self.build("fast/build/aoto-core/old", BEFORE)
        lock = self.home / "target/fast/.cargo-lock"
        with lock.open("w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            self.refused(old)
        self.assertEqual(self.removed(old), [False])

    def test_nothing_goes_while_tests_run(self):
        old = self.build("fast/build/aoto-core/old", BEFORE)
        # 名前だけを借りる。テストの実行ファイルと、次のテストを始める前の nextest。
        for name, place in ((f"{old}/out/core-1", "/"), ("cargo-nextest", self.home / "crates")):
            with subprocess.Popen([name, "60"], executable=shutil.which("sleep"), cwd=place) as running:
                try:
                    self.refused(old)
                finally:
                    running.kill()
        # ほかの作業場所の cargo は、かまわない。
        with subprocess.Popen(["cargo", "60"], executable=shutil.which("sleep"), cwd=self.home.parent) as running:
            try:
                self.assertEqual(self.removed(old), [False])
            finally:
                running.kill()


if __name__ == "__main__":
    unittest.main()
