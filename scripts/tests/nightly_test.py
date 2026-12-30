#!/usr/bin/env python3
"""scripts/nightly.py のテスト。cargo もネットワークも使わない (`scripts/check.sh ci` が呼ぶ)。"""
import argparse
import contextlib
import importlib.util
import io
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("nightly", ROOT / "scripts" / "nightly.py")
nightly = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(nightly)

SEED = "cc " + "0f" * 32
OTHER = "cc " + "a1" * 32
TEST = {"binary": "aoto-core::notes", "name": "own", "seconds": 1.0}


def fallen(seed, value, why="assertion failed: `(left == right)`"):
    return (
        f"\nthread 'own' panicked at crates/aoto-core/tests/notes.rs:9:1:\nTest failed: {why}\n"
        f"  left: `1`.\nminimal failing input: {value}\n\tsuccesses: 7\n\tlocal rejects: 0\n\tglobal rejects: 0\n\n"
        f"proptest: Saving this and future failures in {ROOT}/crates/aoto-core/tests/notes.proptest-regressions\n"
        f"proptest: If this test was run on a CI system, you may wish to add the following line\n{seed}\n"
    )


class Machine:
    """決まった速さで動く、偽のテスト。`fails(何回め, 倍率)` が出力を返せば、落ちる。"""

    def __init__(self, pace=1.0, fails=lambda round, times: None):
        self.now, self.pace, self.fails, self.rounds, self.forgotten = 0.0, pace, fails, [], []

    def once(self, _test, times, limit):
        self.rounds.append(times)
        output = self.fails(len(self.rounds), times)
        spent = self.pace * times
        if spent > limit:
            self.now += limit
            return "cut", limit, output or ""
        self.now += spent
        return ("failed" if output else "ok"), spent, output or ""

    def search(self, budget):
        return nightly.search(TEST, budget, self.once, self.forgotten.append, lambda: self.now)


class Search(unittest.TestCase):
    def test_the_number_grows_and_the_time_is_kept(self):
        machine = Machine()
        found = machine.search(300)
        self.assertEqual(machine.rounds[:4], [1, 4, 16, 64])
        self.assertEqual(found["seen"], sum(machine.rounds))
        self.assertLessEqual(machine.now, 300)
        self.assertGreater(machine.now, 240)
        self.assertEqual((found["found"], found["cut"]), ([], 0))

    def test_a_round_cut_by_the_clock_is_not_counted(self):
        # 3 回めから、急に遅くなる。
        machine = Machine()
        machine.fails = lambda round, times: setattr(machine, "pace", 100.0) if round == 3 else None
        found = machine.search(300)
        self.assertEqual((found["seen"], found["rounds"], found["cut"]), (5, 2, 1))
        self.assertIn("数えていない", nightly.said(found))

    def test_a_test_slower_than_its_time_says_that_nothing_was_seen(self):
        found = nightly.search(TEST | {"seconds": 900}, 300, None, None, lambda: 0.0)
        self.assertEqual(nightly.said(found), "終わりまで見た回がない")

    def test_one_known_bug_does_not_hide_a_second_one(self):
        outputs = {2: fallen(SEED, "[1]"), 3: fallen(OTHER, "[1]"), 5: fallen("cc " + "b2" * 32, "[2, 3]")}
        machine = Machine(fails=lambda round, times: outputs.get(round))
        found = machine.search(300)["found"]
        self.assertEqual([(own["input"], len(own["seeds"])) for own in found], [("[1]", 2), ("[2, 3]", 1)])
        # 残すと、次の回がはじめに試して、同じところで落ちる。
        self.assertEqual(machine.forgotten[0], [SEED])
        self.assertGreater(len(machine.rounds), 5)

    def test_the_same_bug_again_and_again_ends_the_search(self):
        machine = Machine(pace=0.01, fails=lambda round, times: fallen(f"cc {round:064x}", "[1]"))
        found = machine.search(300)["found"]
        self.assertEqual(len(machine.rounds), 1 + nightly.SAME)
        self.assertEqual((len(found), len(found[0]["seeds"])), (1, nightly.SAME))

    def test_a_failure_whose_shrinking_was_cut_is_still_told(self):
        machine = Machine(pace=1000.0, fails=lambda round, times: "thread 'own' panicked at a.rs:1:1:\nboom\n")
        found = machine.search(300)["found"]
        self.assertEqual((found[0]["unfinished"], found[0]["why"]), (True, "boom"))


class Output(unittest.TestCase):
    def test_the_seed_the_input_and_the_reason_are_read(self):
        own = nightly.failure(fallen(SEED, "[\n    Play(\n        1,\n    ),\n]"))
        self.assertEqual(own["seeds"], [SEED])
        self.assertEqual(own["input"], "[\n    Play(\n        1,\n    ),\n]")
        self.assertEqual(own["why"], "assertion failed: `(left == right)`")

    def test_no_path_of_a_machine_gets_out(self):
        text = f"{ROOT}/crates/a.rs と /home/runner/work/x と \"/Users/someone/b c\" と /tmp/d.wav と crates/tmp/e"
        self.assertEqual(nightly.clean(text), "crates/a.rs と <path> と \"<path> c\" と <path> と crates/tmp/e")
        self.assertLess(len(nightly.clean("x" * 99_999)), nightly.LONGEST + 50)

    def test_a_seed_is_taken_out_of_its_file_and_the_others_stay(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "crates/a/tests/proptest-regressions/b.txt"
            path.parent.mkdir(parents=True)
            path.write_text(f"# 説明\n{OTHER} # shrinks to 1\n{SEED} # shrinks to 2\n")
            nightly.forget([SEED], Path(folder))
            self.assertEqual(path.read_text(), f"# 説明\n{OTHER} # shrinks to 1\n")
            nightly.forget([], Path(folder))
            self.assertEqual(path.read_text(), f"# 説明\n{OTHER} # shrinks to 1\n")


class Once(unittest.TestCase):
    def ran(self, script, limit):
        with tempfile.TemporaryDirectory() as folder:
            exe = Path(folder) / "own"
            exe.write_text("#!/bin/sh\n" + script)
            exe.chmod(0o755)
            return nightly.once({"exe": str(exe), "name": "deep::own", "cwd": folder}, 16, limit)

    def test_one_test_is_asked_for_with_its_number(self):
        end, _, output = self.ran('echo "$* times=$AOTO_CASES_TIMES"', 10)
        self.assertEqual((end, output), ("ok", "--exact deep::own --nocapture times=16\n"))
        self.assertEqual(self.ran("exit 101", 10)[0], "failed")

    def test_a_test_is_stopped_with_everything_it_started(self):
        # 子が残ると、出力を握ったまま動き続ける。
        # 混んだマシンでは、シェルが書き始める前に切れることがある。そのときだけ、長く待ってやり直す。
        for limit in (0.5, 5, 15):
            end, spent, output = self.ran("echo began; sleep 60 & sleep 60", limit)
            self.assertEqual(end, "cut")
            self.assertLess(spent, limit + 10)
            if output:
                break
        self.assertEqual(output, "began\n")


class Plan(unittest.TestCase):
    def test_the_shards_hold_every_test_once_and_take_the_same_time(self):
        tests = [{"binary": "a", "name": str(own), "seconds": 900.0 if own < 3 else 1.0} for own in range(60)]
        shards = nightly.share(tests, 3, 300)
        self.assertEqual(sorted(int(own["name"]) for shard in shards for own in shard), list(range(60)))
        loads = [sum(max(300, own["seconds"]) for own in shard) for shard in shards]
        self.assertLessEqual(max(loads) - min(loads), 300)

    def test_the_tests_that_watch_the_memory_are_known_from_nextest(self):
        watch = nightly.watched((ROOT / ".config/nextest.toml").read_text(encoding="utf-8"))
        self.assertTrue(watch("aoto-engine::realtime", "any"))
        self.assertTrue(watch("aoto-engine", "chain::no_alloc::own"))
        self.assertTrue(watch("aoto-engine", "deep_in_a_small_stack"))
        self.assertFalse(watch("aoto-engine", "chain::own"))

    def test_a_test_without_a_result_is_named(self):
        plans = [{"shards": [[TEST], [TEST | {"name": "two"}]]}]
        self.assertEqual(nightly.missing(plans, [{"test": "aoto-core::notes own"}]), ["aoto-core::notes two"])


class Issue(unittest.TestCase):
    def results(self, *found):
        return [{"test": "aoto-core::notes own", "seen": 1, "cut": 0, "found": list(found)}]

    def written(self, results, listed=()):
        calls = []

        def gh(*arguments):
            if arguments[:2] == ("issue", "list"):
                return json.dumps(list(listed))
            text = Path(arguments[arguments.index("--body-file") + 1]).read_text(encoding="utf-8")
            calls.append((arguments[1], text))
            return "url\n"

        nightly.write_issue(results, "note", gh)
        return calls

    def issue(self, body, title=nightly.TITLE, login="app/github-actions"):
        return {"number": 7, "title": title, "author": {"login": login}, "body": body}

    def test_nothing_found_writes_nothing(self):
        self.assertEqual(self.written(self.results(), [self.issue("")]), [])

    def test_what_was_found_goes_into_one_issue_and_a_known_test_only_grows(self):
        first = nightly.failure(fallen(SEED, "[1]"))
        ((act, body),) = self.written(self.results(first))
        self.assertEqual(act, "create")
        self.assertIn(SEED, body)
        # 同じもの: seed が増えるだけで、知らせない。
        again = nightly.failure(fallen(OTHER, "[1]"))
        ((act, body),) = self.written(self.results(again), [self.issue(body)])
        self.assertEqual(act, "edit")
        self.assertTrue(SEED in body and OTHER in body)
        self.assertEqual(body.count("### "), 1)
        # 違うもの: 知らせる。
        calls = self.written(self.results(nightly.failure(fallen(SEED, "[2]"))), [self.issue(body)])
        self.assertEqual([act for act, _ in calls], ["edit", "comment"])

    def test_an_issue_of_somebody_else_is_never_touched(self):
        found = self.results(nightly.failure(fallen(SEED, "[1]")))
        for other in (self.issue("", login="somebody"), self.issue("", title="another")):
            self.assertEqual([act for act, _ in self.written(found, [other])], ["create"])

    def test_the_text_of_a_test_stays_inside_its_fence(self):
        evil = "```\n````\n<!-- --> @somebody `x` $(touch /tmp/own)\n````"
        own = {"seeds": [SEED], "input": evil, "why": "--> <!--"}
        ((_, body),) = self.written(self.results(own))
        self.assertIn(f"`````text\n{evil}\n`````", body)
        self.assertEqual(nightly.known(body), {"aoto-core::notes own": [own]})
        self.assertEqual(nightly.STATE.search(body).end() + 1, len(body))

    def test_a_long_body_is_cut_to_what_github_takes(self):
        many = [
            {"test": f"a {own}", "seen": 1, "cut": 0, "found": [{"seeds": [SEED], "input": "あ" * 4_000, "why": "w"}]}
            for own in range(60)
        ]
        ((_, body),) = self.written(many)
        self.assertLess(len(body), 65_536)
        self.assertEqual(len(nightly.known(body)), 60)
        # 次の夜、同じものを、切っていない例で見つけても、新しいものにはならない。
        for own in many:
            own["found"][0]["seeds"] = [OTHER]
        ((act, again),) = self.written(many, [self.issue(body)])
        self.assertEqual(act, "edit")
        self.assertEqual({len(own) for own in nightly.known(again).values()}, {1})
        self.assertIn(OTHER, again)


class Report(unittest.TestCase):
    def ended(self, *found, tests=("own",)):
        """(終わりの値, issue に書いた回数, エラーに言ったこと)。"""
        with tempfile.TemporaryDirectory() as folder:
            plan = {"shards": [[TEST | {"name": name} for name in tests]]}
            Path(folder, "plan.json").write_text(json.dumps(plan), encoding="utf-8")
            result = [{"test": "aoto-core::notes own", "seen": 1, "cut": 0, "found": list(found)}]
            Path(folder, "result-1.json").write_text(json.dumps(result), encoding="utf-8")
            told = io.StringIO()
            with mock.patch.object(nightly, "write_issue", return_value="") as written, \
                    mock.patch.dict(nightly.os.environ), \
                    contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(told):
                nightly.os.environ.pop("GITHUB_STEP_SUMMARY", None)
                code = nightly.report(argparse.Namespace(folder=folder, issue=True))
            return code, written.call_count, told.getvalue()

    def test_a_night_that_found_something_ends_red_after_the_issue_is_written(self):
        code, written, told = self.ended(nightly.failure(fallen(SEED, "[1]")))
        self.assertEqual((code, written), (1, 1))
        self.assertIn("aoto-core::notes own", told)

    def test_only_a_night_that_ran_everything_and_found_nothing_is_green(self):
        self.assertEqual(self.ended(), (0, 1, ""))
        code, written, told = self.ended(tests=("own", "two"))
        self.assertEqual((code, written), (1, 1))
        self.assertIn("1 個のテストの結果がありません", told)


class Workflow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        text = subprocess.run(
            ["ruby", "-ryaml", "-rjson", "-e", "puts JSON.generate(YAML.load(STDIN.read))"],
            input=(ROOT / ".github/workflows/nightly.yml").read_text(encoding="utf-8"), capture_output=True, text=True, check=True,
        ).stdout
        cls.workflow = json.loads(text)
        cls.jobs = cls.workflow["jobs"]

    def test_only_the_job_that_runs_no_tests_may_write_an_issue(self):
        self.assertEqual(self.workflow["permissions"], {"contents": "read"})
        own = {name: job["permissions"] for name, job in self.jobs.items() if "permissions" in job}
        self.assertEqual(own, {"report": {"contents": "read", "issues": "write"}})
        for step in self.jobs["report"]["steps"]:
            self.assertNotRegex(step.get("run", ""), r"cargo|npm|nightly\.py (plan|run)")

    def test_no_expression_is_interpolated_into_a_shell_line(self):
        for name, job in self.jobs.items():
            for step in job["steps"]:
                self.assertNotIn("${{", step.get("run", ""), name)

    def test_every_shard_of_the_plan_is_run(self):
        shards = self.jobs["run"]["strategy"]["matrix"]["shard"]
        plan = " ".join(step.get("run", "") for step in self.jobs["plan"]["steps"])
        self.assertEqual(shards, list(range(1, int(re.search(r"--shards (\d+)", plan)[1]) + 1)))
        self.assertIs(self.jobs["run"]["strategy"]["fail-fast"], False)

    def test_it_never_runs_for_a_pull_request(self):
        # YAML の `on` は、Ruby では true になる。
        self.assertEqual(set(self.workflow.get("on") or self.workflow["true"]), {"schedule", "workflow_dispatch"})


if __name__ == "__main__":
    unittest.main()
