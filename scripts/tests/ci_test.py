#!/usr/bin/env python3
"""CI の定義 (.github/workflows/ci.yml) と、その判定のスクリプトのテスト。scripts/check.sh ci が呼ぶ。

ネットワークは使わない。gh は、用意した答えを返す偽物に置き換え、git は一時的なリポジトリを使う。
答えの形は、GitHub が PR #97 の実行に返したものから、判定が読む項目を抜き出したもの。
"""
import contextlib
import copy
import importlib.util
import io
import json
import os
import re
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
REPO = "ushiotto/aoto"
CI = ".github/workflows/ci.yml"
HEAD = "c6cfb6faa35fe3f2ecde3f0d0ad5be64d49459ed"
MERGE = "653efdeb378c849ac6e31b73fb95389115a131bb"
OTHER = "0123456789abcdef0123456789abcdef01234567"
PR_RUN, PR_JOB, MAIN_RUN, MAIN_JOB = 101, 1001, 202, 2002
PR_RUNS = "actions/workflows/ci.yml/runs?event=pull_request&per_page=100"
MAIN_RUNS = "actions/workflows/ci.yml/runs?branch=main&per_page=30"
CACHES = "actions/caches?ref=refs/heads/main&key=v0-rust-desktop-Darwin-&per_page=100"

FAKE_GH = """#!/bin/sh
[ "$1" = api ] && shift
[ "$1" = --allow-escape-sequences ] && shift
cat "$FAKE_ANSWERS/$(printf %s "$1" | tr -c 'A-Za-z0-9' _)" 2>/dev/null || { echo "gh: HTTP 403" >&2; exit 1; }
"""


def ago(days):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - days * 86400))


def jobs_path(run):
    return f"actions/runs/{run}/jobs?filter=latest&per_page=100"


def job(run, job_id, head, conclusion="success", status="completed", days=1):
    return {
        "id": job_id, "run_id": run, "name": "desktop", "head_sha": head,
        "status": status, "conclusion": conclusion, "started_at": ago(days),
    }


def log(*merges):
    fetch = "2026-12-25T09:35:21.1Z [command]/opt/homebrew/bin/git -c protocol.version=2 fetch --no-tags --depth=1 origin"
    return "".join(f"{fetch} +{merge}:refs/remotes/pull/97/merge\n" for merge in merges)


def read_workflow(text):
    """ワークフローの定義 (YAML)。Python の標準ライブラリは読めないので、Ruby (macOS と CI の Linux に入っている) に読ませる。"""
    return json.loads(subprocess.run(
        ["ruby", "-ryaml", "-rjson", "-e", "puts JSON.generate(YAML.load(STDIN.read))"],
        input=text, capture_output=True, text=True, check=True,
    ).stdout)


class Repository:
    """main に 2 つ commit があるリポジトリ。1 つめが、main で最後に desktop が通った commit。"""

    def __init__(self, directory):
        self.path = Path(directory)
        self.git("init", "-q")
        self.write("Cargo.lock", "1")
        self.write("src.rs", "1")
        self.base = self.commit()
        self.write("src.rs", "2")
        self.sha = self.commit()

    def git(self, *args):
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        return subprocess.run(
            ["git", "-c", "core.hooksPath=/dev/null", *identity, *args],
            cwd=self.path, check=True, capture_output=True, text=True,
        ).stdout.strip()

    def write(self, name, text):
        path = self.path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "x")
        return self.git("rev-parse", "HEAD")


class DesktopProof(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.repo = self.make_repository()
        self.tree = self.repo.git("rev-parse", "HEAD^{tree}")
        self.answers = {
            PR_RUNS: {"workflow_runs": [self.pr_run()]},
            jobs_path(PR_RUN): {"jobs": [job(PR_RUN, PR_JOB, HEAD)]},
            f"actions/jobs/{PR_JOB}/logs": log(MERGE),
            f"git/commits/{MERGE}": {
                "sha": MERGE, "tree": {"sha": self.tree}, "parents": [{"sha": self.repo.base}, {"sha": HEAD}],
            },
            MAIN_RUNS: {"workflow_runs": [self.main_run(MAIN_RUN, self.repo.base)]},
            jobs_path(MAIN_RUN): {"jobs": [job(MAIN_RUN, MAIN_JOB, self.repo.base)]},
            CACHES: {"actions_caches": [
                {"ref": "refs/heads/main", "key": "v0-rust-desktop-Darwin-arm64-1-2", "last_accessed_at": ago(0)},
            ]},
        }

    def make_repository(self):
        path = self.directory / "repo"
        (path / "scripts").mkdir(parents=True)
        # スクリプトは自分の親のディレクトリへ移るので、一時的なリポジトリの中に置く。
        script = path / "scripts" / "ci-desktop-proof.sh"
        script.write_text((ROOT / "scripts" / "ci-desktop-proof.sh").read_text())
        script.chmod(0o755)
        return Repository(path)

    def pr_run(self, **changes):
        run = {
            "id": PR_RUN, "event": "pull_request", "path": CI, "head_sha": HEAD, "head_branch": "work",
            "repository": {"full_name": REPO}, "head_repository": {"full_name": REPO},
            "head_commit": {"tree_id": self.tree},
        }
        return {**run, **changes}

    def main_run(self, run_id, sha, **changes):
        run = {
            "id": run_id, "event": "push", "path": CI, "head_sha": sha, "head_branch": "main",
            "repository": {"full_name": REPO}, "head_repository": {"full_name": REPO},
        }
        return {**run, **changes}

    def decide(self, **environment):
        answers = self.directory / "answers"
        answers.mkdir(exist_ok=True)
        for path, answer in self.answers.items():
            name = re.sub(r"[^A-Za-z0-9]", "_", f"repos/{REPO}/{path}")
            (answers / name).write_text(answer if isinstance(answer, str) else json.dumps(answer))
        binaries = self.directory / "bin"
        binaries.mkdir(exist_ok=True)
        (binaries / "gh").write_text(FAKE_GH)
        (binaries / "gh").chmod(0o755)
        output = self.directory / "output"
        output.write_text("")
        result = subprocess.run(
            [str(self.repo.path / "scripts" / "ci-desktop-proof.sh")],
            env={
                **os.environ, "PATH": f"{binaries}:{os.environ['PATH']}", "FAKE_ANSWERS": str(answers),
                "GITHUB_EVENT_NAME": "push", "GITHUB_REF": "refs/heads/main", "GITHUB_REPOSITORY": REPO,
                "GITHUB_SHA": self.repo.sha, "GITHUB_RUN_ID": "1", "GITHUB_OUTPUT": str(output), **environment,
            },
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def assert_runs(self, reason, **environment):
        answer = self.decide(**environment)
        self.assertEqual(answer["decision"], "run", answer)
        self.assertIn(reason, answer["evidence"])

    # --- 証拠 ---

    def test_same_tree_success_is_verified_and_names_its_evidence(self):
        answer = self.decide()
        self.assertEqual(answer["decision"], "verified", answer)
        for part in (self.tree, HEAD, MERGE, str(PR_RUN), str(PR_JOB)):
            self.assertIn(part, answer["evidence"])

    def test_same_tree_without_a_successful_desktop_runs(self):
        for status, conclusion in [
            ("completed", "cancelled"), ("completed", "failure"), ("completed", "skipped"),
            ("completed", "timed_out"), ("completed", "neutral"), ("in_progress", None), ("queued", None),
        ]:
            with self.subTest(status=status, conclusion=conclusion):
                self.answers[jobs_path(PR_RUN)] = {"jobs": [job(PR_RUN, PR_JOB, HEAD, conclusion, status)]}
                self.assert_runs("成功した実行がありません")

    def test_a_later_candidate_with_a_success_is_used(self):
        cancelled = self.pr_run(id=99)
        self.answers[PR_RUNS]["workflow_runs"].insert(0, cancelled)
        self.answers[jobs_path(99)] = {"jobs": [job(99, 999, HEAD, "cancelled")]}
        self.assertEqual(self.decide()["decision"], "verified")

    def test_different_head_tree_runs(self):
        self.answers[PR_RUNS]["workflow_runs"] = [self.pr_run(head_commit={"tree_id": OTHER})]
        self.assert_runs("PR の実行がありません")

    def test_same_head_tree_but_different_tested_merge_tree_runs(self):
        self.answers[f"git/commits/{MERGE}"]["tree"]["sha"] = OTHER
        self.assert_runs("成功した実行がありません")

    def test_tested_commit_that_is_not_the_merge_of_the_head_runs(self):
        self.answers[f"git/commits/{MERGE}"]["parents"][1]["sha"] = OTHER
        self.assert_runs("成功した実行がありません")

    def test_success_from_a_fork_runs(self):
        for repository in ({"full_name": "someone/aoto"}, None):
            with self.subTest(repository=repository):
                self.answers[PR_RUNS]["workflow_runs"] = [self.pr_run(head_repository=repository)]
                self.assert_runs("PR の実行がありません")

    def test_success_of_another_workflow_with_the_same_job_name_runs(self):
        self.answers[PR_RUNS]["workflow_runs"] = [self.pr_run(path=".github/workflows/other.yml")]
        self.assert_runs("PR の実行がありません")

    def test_ambiguous_data_runs(self):
        good = copy.deepcopy(self.answers)
        two = [job(PR_RUN, PR_JOB, HEAD), job(PR_RUN, PR_JOB + 1, HEAD)]
        for name, path, answer in [
            ("two desktop jobs", jobs_path(PR_RUN), {"jobs": two}),
            ("no desktop job", jobs_path(PR_RUN), {"jobs": []}),
            ("two tested commits in the log", f"actions/jobs/{PR_JOB}/logs", log(MERGE, OTHER)),
            ("no tested commit in the log", f"actions/jobs/{PR_JOB}/logs", "nothing\n"),
        ]:
            with self.subTest(name):
                self.answers = {**copy.deepcopy(good), path: answer}
                self.assert_runs("desktop を実行します")

    def test_any_api_failure_runs(self):
        good = self.answers
        for path in good:
            with self.subTest(path):
                self.answers = {key: value for key, value in good.items() if key != path}
                for old in (self.directory / "answers").glob("*"):
                    old.unlink()
                self.assert_runs("desktop を実行します")

    def test_empty_or_broken_answers_run(self):
        good = self.answers
        for path in good:
            for answer in ("", "{}", "not json", '{"workflow_runs": [], "jobs": [], "actions_caches": []}'):
                with self.subTest(path=path, answer=answer):
                    self.answers = {**good, path: answer}
                    self.assert_runs("desktop を実行します")

    # --- きっかけ ---

    def test_other_events_and_branches_run(self):
        self.assert_runs("push ではありません", GITHUB_EVENT_NAME="pull_request", GITHUB_REF="refs/pull/97/merge")
        self.assert_runs("push ではありません", GITHUB_EVENT_NAME="pull_request")
        self.assert_runs("push ではありません", GITHUB_EVENT_NAME="workflow_dispatch")
        self.assert_runs("main ではありません", GITHUB_REF="refs/heads/work")

    # --- main のキャッシュ ---

    def test_changed_cache_inputs_run(self):
        for name in (
            "Cargo.lock", "Cargo.toml", "crates/a/Cargo.toml", ".cargo/config.toml", "rust-toolchain.toml",
            CI,
        ):
            with self.subTest(name):
                self.repo.git("reset", "-q", "--hard", self.repo.base)
                self.repo.write(name, "changed")
                self.repo.sha = self.repo.commit()
                self.tree = self.repo.git("rev-parse", "HEAD^{tree}")
                self.answers[PR_RUNS]["workflow_runs"] = [self.pr_run()]
                self.answers[f"git/commits/{MERGE}"]["tree"]["sha"] = self.tree
                self.assert_runs("依存かツールの版が変わりました")

    def test_inputs_are_compared_with_the_last_main_run_that_really_ran_desktop(self):
        # 依存が変わった commit で desktop が省かれるか打ち切られていたら、次の commit で実行する。
        self.repo.write("Cargo.lock", "2")
        middle = self.repo.commit()
        self.repo.write("src.rs", "3")
        self.repo.sha = self.repo.commit()
        self.tree = self.repo.git("rev-parse", "HEAD^{tree}")
        self.answers[PR_RUNS]["workflow_runs"] = [self.pr_run()]
        self.answers[f"git/commits/{MERGE}"]["tree"]["sha"] = self.tree
        self.answers[MAIN_RUNS]["workflow_runs"].insert(0, self.main_run(203, middle))
        for conclusion in ("skipped", "cancelled", "failure"):
            with self.subTest(conclusion):
                self.answers[jobs_path(203)] = {"jobs": [job(203, 2003, middle, conclusion)]}
                self.assert_runs("依存かツールの版が変わりました")
        self.answers[jobs_path(203)] = {"jobs": [job(203, 2003, middle)]}
        self.assertEqual(self.decide()["decision"], "verified")

    def test_the_run_that_is_asking_is_not_its_own_last_main_run(self):
        # この実行も main の一覧の先頭に載るが、desktop はこの答えを待っているので、まだジョブがない。
        self.answers[MAIN_RUNS]["workflow_runs"].insert(0, self.main_run(204, self.repo.sha))
        self.answers[jobs_path(204)] = {"jobs": []}
        self.assertEqual(self.decide(GITHUB_RUN_ID="204")["decision"], "verified")
        # 自分以外の実行で desktop が決まらないときは、いままでどおり実行する。
        self.assert_runs("main の実行 204 の desktop ジョブを確かめられません", GITHUB_RUN_ID="205")

    def test_a_run_from_a_branch_called_main_does_not_count_as_main(self):
        for changes in ({"event": "pull_request"}, {"head_repository": {"full_name": "someone/aoto"}}):
            with self.subTest(changes):
                self.answers[MAIN_RUNS]["workflow_runs"] = [self.main_run(MAIN_RUN, self.repo.base, **changes)]
                self.assert_runs("desktop が成功したものがありません")

    def test_a_main_run_older_than_the_limit_runs(self):
        self.answers[jobs_path(MAIN_RUN)] = {"jobs": [job(MAIN_RUN, MAIN_JOB, self.repo.base, days=8)]}
        self.assert_runs("日が過ぎました")

    def test_a_missing_or_unused_main_cache_runs(self):
        cache = self.answers[CACHES]["actions_caches"][0]
        for changes in ({"ref": "refs/pull/97/merge"}, {"key": "v0-rust-core-Linux-x64-1"}, {"last_accessed_at": ago(3)}):
            with self.subTest(changes):
                self.answers[CACHES] = {"actions_caches": [{**cache, **changes}]}
                self.assert_runs("残っていません")


class CiOk(unittest.TestCase):
    def ok(self, event="push", ref="refs/heads/main", decision="verified", **results):
        base = {"core": "success", "test": "success", "test-complete": "success", "deny": "success", "frontend": "success",
                "visual": "success", "bench": "success", "desktop-proof": "success", "desktop": "skipped"}
        base.update({key.replace("_", "-"): value for key, value in results.items()})
        needs = {key: {"result": value, "outputs": {}} for key, value in base.items() if value is not None}
        if "desktop-proof" in needs and decision is not None:
            needs["desktop-proof"]["outputs"] = {"decision": decision, "evidence": "commit abc run 1 job 2"}
        result = subprocess.run(
            [str(ROOT / "scripts" / "ci-ok.sh")],
            env={**os.environ, "NEEDS": json.dumps(needs), "GITHUB_EVENT_NAME": event, "GITHUB_REF": ref},
            capture_output=True, text=True, check=False,
        )
        self.log = result.stdout
        return result.returncode == 0

    def pr(self, **results):
        return self.ok(**{"event": "pull_request", "ref": "refs/pull/1/merge", "decision": None,
                          "desktop_proof": "skipped", "desktop": "success", **results})

    def test_a_verified_skip_on_main_is_ok_and_the_evidence_is_logged(self):
        self.assertTrue(self.ok())
        self.assertIn("commit abc run 1 job 2", self.log)

    def test_a_full_run_on_main_is_ok(self):
        self.assertTrue(self.ok(decision="run", desktop="success"))

    def test_a_skip_for_any_other_reason_fails(self):
        self.assertFalse(self.ok(decision="run"))
        self.assertFalse(self.ok(decision=None))
        self.assertFalse(self.ok(decision=""))
        for result in ("failure", "cancelled", "skipped"):
            self.assertFalse(self.ok(desktop_proof=result), result)

    def test_a_job_that_did_not_succeed_fails_on_main_and_on_pull_requests(self):
        for check in (self.ok, self.pr):
            for name in ("core", "test", "test_complete", "deny", "frontend", "visual", "bench", "desktop"):
                for result in ("failure", "cancelled", "skipped"):
                    if (check, name, result) == (self.ok, "desktop", "skipped"):
                        continue
                    with self.subTest(check=check.__name__, name=name, result=result):
                        self.assertFalse(check(**{name: result}))

    def test_a_pull_request_needs_desktop_even_if_the_proof_says_verified(self):
        self.assertTrue(self.pr())
        self.assertFalse(self.pr(desktop="skipped", desktop_proof="success", decision="verified"))
        self.assertFalse(self.pr(desktop="skipped", desktop_proof="skipped", decision="verified"))

    def test_a_manual_run_needs_desktop(self):
        self.assertTrue(self.pr(event="workflow_dispatch", ref="refs/heads/main"))
        self.assertFalse(self.pr(event="workflow_dispatch", ref="refs/heads/main", desktop="skipped"))

    def test_a_missing_job_fails(self):
        self.assertFalse(self.ok(desktop=None))
        self.assertFalse(self.ok(desktop_proof=None, decision=None, desktop="success"))
        for check in (self.ok, self.pr):
            self.assertFalse(check(test=None))
            self.assertFalse(check(test_complete=None))


class Workflow(unittest.TestCase):
    MAIN_PUSH = "github.event_name == 'push' && github.ref == 'refs/heads/main'"

    @classmethod
    def setUpClass(cls):
        cls.workflow = read_workflow((ROOT / CI).read_text(encoding="utf-8"))
        cls.jobs = cls.workflow["jobs"]

    def test_ci_ok_needs_every_other_job(self):
        self.assertEqual(
            sorted(self.jobs["ci-ok"]["needs"]), sorted(set(self.jobs) - {"ci-ok"}),
            "ci.yml にジョブを足したら、ci-ok の needs にも足してください。ないと、そのジョブが落ちてもマージできます。",
        )

    def test_only_desktop_can_be_skipped_and_only_on_a_push_to_main(self):
        conditions = {name: " ".join(str(value["if"]).split()) for name, value in self.jobs.items() if "if" in value}
        unless_verified = (
            f"!cancelled() && !({self.MAIN_PUSH} && needs.desktop-proof.result == 'success'"
            " && needs.desktop-proof.outputs.decision == 'verified')"
        )
        self.assertEqual(
            conditions,
            {
                "desktop-proof": self.MAIN_PUSH,
                "desktop": unless_verified,
                "ci-ok": "always()",
            },
            "ジョブを省く条件が変わりました。PR と手動の実行では、desktop を必ず実行します。省いてよいのは、"
            "main への push で desktop-proof が verified と答えたときだけです。条件を変えるなら scripts/ci-ok.sh も合わせます。",
        )
        self.assertEqual(self.jobs["desktop"]["needs"], "desktop-proof")

    def test_only_desktop_takes_a_runner_of_macos(self):
        self.assertEqual(
            [name for name, value in self.jobs.items() if "macos" in value["runs-on"]], ["desktop"],
            "macOS の実行機は少なく、PR が並ぶと待ちます。macOS でしかできない検査だけを、desktop に置いてください。",
        )

    def test_every_check_of_the_list_has_a_job(self):
        ran = {name for value in self.jobs.values() for step in value["steps"]
               if (step.get("run") or "").startswith("scripts/check.sh ") for name in step["run"].split()[1:]}
        text = (ROOT / "scripts/check.sh").read_text(encoding="utf-8")
        every = re.search(r"all\)\n\s+for name in ([^;]+); do", text)[1].replace("rust", "fmt clippy doc types").split()
        self.assertEqual(ran - {'"test:$SHARD"'}, set(every), "手元の `scripts/check.sh` と、CI のジョブが動かす検査は、同じにしてください。")

    def test_the_window_has_one_list_of_lints(self):
        # `lint` は、`frontend` の前半と同じもの: `lint` だけに足した検査は、CI で動かない。
        scripts = json.loads((ROOT / "apps/desktop/package.json").read_text(encoding="utf-8"))["scripts"]
        self.assertTrue(scripts["check"].startswith("npm run check:lint && "), scripts["check"])
        text = (ROOT / "scripts/check.sh").read_text(encoding="utf-8")
        self.assertIn("(cd apps/desktop && npm run check:lint)", text)

    def test_no_job_can_succeed_without_running_its_steps(self):
        for name, value in self.jobs.items():
            self.assertNotIn("continue-on-error", value, name)
            for step in value["steps"]:
                self.assertNotIn("continue-on-error", step, f"{name}: 失敗したステップを成功に見せないでください。")
                self.assertIn(
                    step.get("if", "always()"), ["always()"],
                    f"{name}: ステップを条件で省くと、検査していないのにジョブが成功します。",
                )

    def test_every_shard_of_the_tests_runs_to_its_end(self):
        shards = self.jobs["test"]["strategy"]["matrix"]["shard"]
        self.assertEqual(
            shards, [f"{n}/{len(shards)}" for n in range(1, len(shards) + 1)],
            "test の matrix には、1/n から n/n まで全部を並べてください。欠けた組のテストは、どこでも動きません。",
        )
        self.assertEqual(set(self.jobs["test"]["strategy"]["matrix"]), {"shard"}, "組を除く指定 (exclude) をしない")
        self.assertIs(self.jobs["test"]["strategy"]["fail-fast"], False, "落ちるテストを 1 度にすべて見せる")
        self.assertEqual(self.jobs["test-complete"]["needs"], "test")
        self.assertIn('scripts/check.sh "test:$SHARD"', [step.get("run") for step in self.jobs["test"]["steps"]])

    def test_only_main_saves_the_rust_cache(self):
        for name, value in self.jobs.items():
            for step in value["steps"]:
                if "rust-cache" in step.get("uses", ""):
                    self.assertEqual(
                        step.get("with", {}).get("save-if"), "${{ github.ref == 'refs/heads/main' }}",
                        f"{name}: PR のキャッシュは main のキャッシュを追い出します。",
                    )

    def test_permissions_are_read_only(self):
        self.assertEqual(self.workflow["permissions"], {"contents": "read"})
        permissions = {name: value["permissions"] for name, value in self.jobs.items() if "permissions" in value}
        self.assertEqual(
            permissions, {"desktop-proof": {"contents": "read", "actions": "read"}},
            "ci.yml の権限は読み取りだけ、必要なジョブにだけ付けてください。",
        )

    def test_no_expression_is_interpolated_into_a_shell_line(self):
        for name, value in self.jobs.items():
            for step in value["steps"]:
                self.assertNotIn(
                    "${{", step.get("run", ""),
                    f"{name}: run の中に式を書かず、env で渡してください (値がシェルの文として実行されます)。",
                )


# 書かなかったときに GitHub が止める時間 (分)。これより短くなければ、決めたことにならない。
UNLIMITED = 360


def without_limit(jobs):
    """`timeout-minutes` を、数で決めていないジョブ。"""
    return [name for name, value in jobs.items()
            if type(value.get("timeout-minutes")) is not int or not 0 < value["timeout-minutes"] < UNLIMITED]


class Limits(unittest.TestCase):
    """どのジョブにも、時間の上限がある。実行機が固まると、ジョブは、何も始めないまま 6 時間待つ (#392)。"""

    def test_every_job_has_a_time_limit(self):
        files = sorted(path for path in (ROOT / ".github/workflows").iterdir() if path.suffix in (".yml", ".yaml"))
        self.assertTrue(files)
        for path in files:
            self.assertEqual(
                without_limit(read_workflow(path.read_text(encoding="utf-8"))["jobs"]), [],
                f"{path.name}: 上のジョブに timeout-minutes を書いてください。いつもの時間の 3 倍ほどの分 (短いものは 5)。",
            )

    def test_a_job_without_a_real_limit_is_found(self):
        jobs = read_workflow("""
jobs:
  good: {runs-on: x, timeout-minutes: 20}
  none: {runs-on: x}
  only-a-step: {runs-on: x, steps: [{run: "true", timeout-minutes: 5}]}
  default: {runs-on: x, timeout-minutes: 360}
  zero: {runs-on: x, timeout-minutes: 0}
  words: {runs-on: x, timeout-minutes: "${{ inputs.minutes }}"}
  yes: {runs-on: x, timeout-minutes: true}
  empty: {runs-on: x, timeout-minutes: }
""")["jobs"]
        # YAML の `yes` は、読むと真偽値になる。
        self.assertEqual(without_limit(jobs), ["none", "only-a-step", "default", "zero", "words", "true", "empty"])


class Pictures(unittest.TestCase):
    """画像だけを撮る実行 (pictures.yml) と、その画像を基準にする scripts/update-visual.sh。"""

    @staticmethod
    def workflow(name):
        return read_workflow((ROOT / ".github/workflows" / name).read_text(encoding="utf-8"))

    def test_it_is_started_by_hand_and_is_no_check_of_a_pull_request(self):
        pictures = self.workflow("pictures.yml")
        # YAML の `on` は、読むと真偽値になる。
        self.assertEqual(pictures["true"], {"workflow_dispatch": None}, "PR や push で動かすと、PR の検査に見えます。")
        self.assertEqual(pictures["permissions"], {"contents": "read"})
        for other in ["ci.yml", "pr.yml", "desktop-arm64.yml"]:
            workflow = self.workflow(other)
            names = {value.get("name", key) for key, value in workflow["jobs"].items()} | set(workflow["jobs"])
            self.assertEqual(
                names & set(pictures["jobs"]), set(),
                f"{other} のジョブと同じ名前にすると、画像を撮っただけの commit が、その検査に通ったように見えます。",
            )

    def test_the_pictures_are_taken_in_the_container_that_compares_them(self):
        [job] = self.workflow("pictures.yml")["jobs"].values()
        visual = self.workflow("ci.yml")["jobs"]["visual"]
        for key in ["container", "runs-on"]:
            self.assertEqual(job[key], visual[key], "撮る環境が違うと、文字の描き方が変わって、基準と合いません。")
        self.assertEqual(job["steps"][-1]["with"], visual["steps"][-1]["with"], "--from-ci は、どちらからも同じように取ります。")
        panels = self.workflow("nightly.yml")["jobs"]["panels"]
        self.assertEqual(panels["container"], visual["container"], "毎晩の panels も、同じ版のブラウザで動かします。")

    def update(self, option, pushed=True, **runs):
        """偽の gh で update-visual.sh を動かす。返すのは、終わり方、言ったこと、基準の画像、gh が受けた依頼。"""
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory, "repo")
            remote = Path(directory, "remote")
            subprocess.run(["git", "init", "-q", "--bare", "-b", "main", remote], check=True)
            home.mkdir()
            repository = Repository(home)
            repository.git("branch", "-M", "main")
            repository.write("scripts/update-visual.sh", (ROOT / "scripts/update-visual.sh").read_text())
            repository.write("apps/desktop/visual/baseline/small/a.png", "old")
            head = repository.commit()
            repository.git("remote", "add", "origin", str(remote))
            repository.git("switch", "-q", "-c", "work")
            repository.git("push", "-q", "origin", "main", *(["work"] if pushed else []))
            tools = Path(directory, "tools")
            tools.mkdir()
            for name, answer in runs.items():
                Path(tools, name).write_text(answer)
            Path(tools, "gh").write_text(f"""#!/bin/sh
echo "$*" >> "{tools}/asked"
case "$*" in
  *"--workflow pictures.yml --commit {head} "*) cat "{tools}/pictures" 2>/dev/null || true ;;
  *"--workflow CI --commit {head} "*) cat "{tools}/ci" 2>/dev/null || true ;;
  "run download "*) for last in "$@"; do :; done; mkdir -p "$last/out/small"; echo "of $3" > "$last/out/small/a.png" ;;
  "workflow run "*) ;;
  *) exit 1 ;;
esac
""")
            # 画像を選んで写すのは visual/adoptPictures.ts (src/test/adoptPictures.test.ts が見る)。ここでは、渡したものを写すだけ。
            Path(home, "apps/desktop/node_modules").mkdir()
            Path(tools, "node").write_text('#!/bin/sh\n[ "$1" = apps/desktop/visual/adoptPictures.ts ] && cp -R "$2/." "$3"\n')
            for name in ["gh", "node"]:
                Path(tools, name).chmod(0o755)
            done = subprocess.run(
                ["sh", home / "scripts/update-visual.sh", option], capture_output=True, text=True,
                env={**os.environ, "PATH": f"{tools}:{os.environ['PATH']}"},
            )
            asked = Path(tools, "asked")
            return (
                done.returncode, done.stdout + done.stderr,
                Path(home, "apps/desktop/visual/baseline/small/a.png").read_text().strip(),
                asked.read_text() if asked.exists() else "",
            )

    def test_the_pictures_of_this_commit_become_the_baseline(self):
        for runs, taken in [
            ({"pictures": "completed/success 7"}, "of 7"),
            ({"pictures": "completed/success 7", "ci": "8"}, "of 7"),
            ({"ci": "8"}, "of 8"),
            ({"pictures": "completed/failure 7", "ci": "8"}, "of 8"),
        ]:
            code, said, baseline, _ = self.update("--from-ci", **runs)
            self.assertEqual((code, baseline), (0, taken), said)

    def test_without_finished_pictures_the_baseline_stays(self):
        for runs, part in [
            ({}, "--take"),
            ({"pictures": "completed/failure 7"}, "--take"),
            ({"pictures": "in_progress/ 7", "ci": "8"}, "gh run watch 7"),
            ({"pictures": "queued/ 7"}, "gh run watch 7"),
        ]:
            code, said, baseline, _ = self.update("--from-ci", **runs)
            self.assertEqual((code, baseline), (1, "old"), said)
            self.assertIn(part, said)

    def test_only_a_pushed_commit_is_taken(self):
        code, said, _, asked = self.update("--take")
        self.assertEqual(code, 0, said)
        self.assertEqual(asked, "workflow run pictures.yml --ref work\n")
        code, said, _, asked = self.update("--take", pushed=False)
        self.assertEqual((code, asked), (1, ""), said)


class Shards(unittest.TestCase):
    """分けて動かしたテストの漏れは、どんな漏れ方でも見つかる (scripts/ci-tests.py)。"""

    ALL = ["a::x one", "a::x two", "b three"]

    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location("ci_tests", ROOT / "scripts/ci-tests.py")
        cls.script = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.script)

    KNOWN = {"inside": 100, "build": {"a": 10}, "tests": {"long": 400.0, "short": 1.0, "usual": 5.0, "gone": 900.0}}

    def test_every_file_is_in_one_group_and_the_weights_are_even(self):
        found = {self.script.INSIDE: [], "long": ["a"], "short": ["a", "b"], **{f"new{n}": ["b"] for n in range(90)}}
        for count in (1, 2, 3, 7):
            groups = self.script.divided(found, self.KNOWN, count)
            self.assertEqual(sorted(own for group in groups for own in group), sorted(found))
            # 並べる順によらない。
            self.assertEqual(groups, self.script.divided(dict(reversed(found.items())), self.KNOWN, count))
        # 載っていないファイルは中央値。ビルドの重さは、持っているクレートの分だけ。
        weigh = {self.script.INSIDE: 100 + 202.5, "long": 410, "short": 12}
        loads = [sum(weigh.get(name, 202.5 + 1) for name in group) for group in self.script.divided(found, self.KNOWN, 2)]
        self.assertLess(abs(loads[0] - loads[1]), 210)

    def test_files_of_one_name_go_together_and_watched_ones_stay_out(self):
        def package(name, *tests):
            kinds = [{"name": name, "kind": ["lib"]}, {"name": "tool", "kind": ["bin"]}]
            return {"name": name, "targets": kinds + [{"name": own, "kind": ["test"]} for own in tests]}

        packages = [package("a", "song", "quiet", "loud"), package("b", "song", "loud"), package("aoto-desktop", "window")]
        self.assertEqual(
            self.script.units({"packages": packages}, {"a::quiet", "a::loud"}),
            {self.script.INSIDE: [], "song": ["a", "b"], "loud": ["b"]},
        )
        self.assertIn("aoto-engine::realtime", self.script.watched())
        self.assertNotIn("aoto-ipc::server", self.script.watched())
        for binary, name in [("a::song", "song"), ("a", self.script.INSIDE), ("a::bin/tool", self.script.INSIDE)]:
            self.assertEqual(self.script.unit(binary), name)

    def test_the_shards_of_this_repository_hold_every_file_once(self):
        """本物の `split` が出す cargo の引数を合わせると、1 組めだけが動かすもののほかの、全部のテストのファイルになる。"""
        found = []
        for shard in ("2/4", "3/4", "4/4"):
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.script.split(shard)
            words = out.getvalue().split()
            found += [word for word in words if word != "--test"]
        files = {
            (path.stem if path.suffix == ".rs" else path.name, path.relative_to(ROOT / "crates").parts[0])
            for path in ROOT.glob("crates/*/tests/*") if path.suffix == ".rs" or (path / "main.rs").exists()
        }
        expected = {name for name, crate in files if f"{crate}::{name}" not in self.script.watched()}
        self.assertEqual(sorted(found), sorted([*expected, "--lib", "--bins"]))

    def test_the_committed_weights_can_be_read(self):
        known = json.loads((ROOT / "scripts/ci-seconds.json").read_text(encoding="utf-8"))
        self.assertEqual(sorted(known), ["build", "inside", "tests"])
        self.assertTrue(known["tests"])
        for weight in [known["inside"], *known["build"].values(), *known["tests"].values()]:
            self.assertGreaterEqual(weight, 0)

    def test_only_the_seconds_of_the_shared_tests_are_remembered(self):
        records = [
            {"doc": True, "alone": [], "seconds": {"w::w one": 90.0}},
            {"doc": False, "alone": ["a::x two"], "seconds": {"a::x one": 0.1, "a::x two": 3.0, "a in": 1.0}},
            {"doc": False, "alone": [], "seconds": {"b::x z": 0.2, "b::bin/c z": 2.0}},
        ]
        # 独り占めする 3 秒は、4 つ並べられる 12 秒と同じ重さ。
        self.assertEqual(
            self.script.remembered(records, self.KNOWN),
            {**self.KNOWN, "tests": {self.script.INSIDE: 3.0, "x": 12.3}},
        )

    def test_a_test_over_the_limit_is_named_with_what_to_do(self):
        junit = '<testsuites><testsuite name="a::x"><testcase name="one" time="%s"/></testsuite></testsuites>'
        limit = self.script.LIMIT
        self.assertEqual(self.script.too_slow(self.script.timed(junit % limit)), "")
        said = self.script.too_slow(self.script.timed(junit % (limit + 5)))
        for part in (f"{limit + 5} 秒: a::x one", "aoto_cases::usual", "scripts/check.sh fast -p"):
            self.assertIn(part, said)

    def check(self, *records):
        with tempfile.TemporaryDirectory() as directory:
            for number, record in enumerate(records):
                # download-artifact は、artifact ごとのディレクトリに置く。
                path = Path(directory, f"test-shard-{number}", "x.json")
                path.parent.mkdir()
                path.write_text(json.dumps(record))
            answer = subprocess.run(
                [ROOT / "scripts/ci-tests.py", "check", directory],
                env={key: value for key, value in os.environ.items() if key != "GITHUB_OUTPUT"},
                capture_output=True, text=True, check=False,
            )
            return answer.returncode, answer.stderr

    def shard(self, number, ran, **changes):
        seconds = dict.fromkeys(ran, 1.0)
        return {"shard": number, "of": 2, "doc": number == 1, "ran": ran, "all": self.ALL if number == 1 else None, "alone": [], "seconds": seconds, **changes}

    def test_shards_that_add_up_to_every_test_pass(self):
        self.assertEqual(self.check(self.shard(1, self.ALL[:2]), self.shard(2, self.ALL[2:])), (0, ""))

    def test_anything_missing_fails_and_is_named(self):
        first, second = self.shard(1, self.ALL[:2]), self.shard(2, self.ALL[2:])
        for name, records, reason in [
            ("no record", [], "記録が 1 つもありません"),
            ("a forgotten shard", [first], "2 組のはず"),
            ("a forgotten shard that has every test", [self.shard(1, self.ALL)], "2 組のはず"),
            ("the same shard twice", [first, first], "2 組のはず"),
            ("a test that no shard ran", [first, self.shard(2, [])], "どの組でも動いていません: b three"),
            ("different numbers of shards", [first, {**second, "of": 3}], "組の数が揃っていません"),
            ("different lists", [first, {**second, "all": [*self.ALL, "c"]}], "テストの一覧が違います"),
            ("no list of every test", [{**first, "all": None}, second], "一覧がありません"),
            ("a test that ran twice", [first, self.shard(2, self.ALL[1:])], "2 度動いています: a::x two"),
            ("a test nobody listed", [first, self.shard(2, ["b three", "c"])], "一覧にないテスト"),
            ("no doc tests", [{**first, "doc": False}, second], "文書のテスト"),
        ]:
            with self.subTest(name):
                code, message = self.check(*records)
                self.assertEqual(code, 1)
                self.assertIn(reason, message)

    def test_tests_that_watch_the_clock_have_the_machine_alone(self):
        config = (ROOT / ".config/nextest.toml").read_text(encoding="utf-8")
        for path in sorted(ROOT.glob("crates/*/tests/**/*.rs")):
            if not re.search(r"\bInstant::now\(|\brecv_timeout\(", path.read_text(encoding="utf-8")):
                continue
            crate, _, binary = path.relative_to(ROOT / "crates").parts[:3]
            name = f"binary_id({crate}::{binary.removesuffix('.rs')})"
            self.assertIn(
                name, config,
                f"{path.relative_to(ROOT)} は時間を見ています。並べて動くほかのテストに遅らされないように、"
                f".config/nextest.toml の overrides に {name} を足してください。",
            )


class Disk(unittest.TestCase):
    """空きの検査。df と du は、用意した大きさ (GB) を返す偽物に置き換える。"""

    def check(self, free, used=0, **environment):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory, "target")
            target.mkdir()
            answers = {
                "df": f"Filesystem 1024-blocks Used Available Capacity Mounted\n/dev/disk 1 1 {free * 1000000} 1% /",
                "du": f"{used * 1000000}\t{target}",
            }
            for name, answer in answers.items():
                fake = Path(directory, name)
                fake.write_text(f"#!/bin/sh\ncat <<'EOF'\n{answer}\nEOF\n")
                fake.chmod(0o755)
            path = f"{directory}:{os.environ['PATH']}"
            known = {key: value for key, value in os.environ.items() if key != "GITHUB_ACTIONS"}
            done = subprocess.run(
                [ROOT / "scripts/check-disk.sh"], capture_output=True, text=True,
                env={**known, "PATH": path, "CARGO_TARGET_DIR": str(target), **environment},
            )
            self.assertEqual(done.stdout, "")
            self.assertTrue(target.is_dir())
            return done.returncode, done.stderr

    def test_too_little_room_stops_and_says_what_to_remove(self):
        for free in [0, 14]:
            code, said = self.check(free, used=97)
            self.assertEqual(code, 1)
            for part in [f" {free} GB", "97 GB", "cargo clean --profile fast", "--profile dev"]:
                self.assertIn(part, said)

    def test_a_large_target_is_only_mentioned(self):
        for free in [15, 59]:
            code, said = self.check(free, used=40)
            self.assertEqual(code, 0)
            self.assertIn("cargo clean", said)

    def test_enough_room_says_nothing(self):
        self.assertEqual(self.check(15, used=39), (0, ""))
        self.assertEqual(self.check(60, used=500), (0, ""))

    def test_a_runner_of_github_is_not_checked(self):
        self.assertEqual(self.check(0, GITHUB_ACTIONS="true"), (0, ""))

    def test_every_check_starts_with_it(self):
        lines = (ROOT / "scripts/check.sh").read_text().splitlines()
        self.assertLess(lines.index("./scripts/check-disk.sh"), lines.index('if [ "${1-}" = fast ]; then'))


class Arm64(unittest.TestCase):
    """main の Apple シリコンの検査が本当に落ちたら、マージが止まる。実行機が取れないだけなら、上限までは止まらない。"""

    HEAD_TREE = "head-tree"

    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location("ci_arm64", ROOT / "scripts/ci-arm64.py")
        cls.script = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.script)

    def setUp(self):
        self.runs, self.jobs, self.notes = [], {}, {}
        self.commits = [f"tree{n}" for n in range(20)]  # 新しいほうから

    def run_of(self, tree, *attempts):
        """`tree` の実行を足す。`attempts` は古い試行から順の結果。"""
        number = 1000 + len(self.runs)
        self.jobs[number] = []
        for attempt, name in enumerate(attempts, 1):
            conclusion, steps, note = {
                "success": ("success", [1], None), "failure": ("failure", [1], None),
                "timed_out": ("timed_out", [1], None), "stopped": ("cancelled", [], "The run was canceled by @x."),
                "no runner": ("cancelled", [], "The job was not acquired by Runner of type hosted even after multiple attempts"),
                "running": (None, [1], None),
            }[name]
            job_id = number * 10 + attempt
            self.jobs[number].append({
                "id": job_id, "name": "desktop-arm64", "run_attempt": attempt, "steps": steps, "conclusion": conclusion,
                "status": "in_progress" if name == "running" else "completed",
            })
            self.notes[job_id] = [{"message": note}] if note else []
        self.runs.append({
            "id": number, "html_url": f"https://run/{number}", "head_commit": {"tree_id": tree},
            "head_sha": f"{tree}-sha", "head_branch": "main", "path": ".github/workflows/desktop-arm64.yml",
            "status": "in_progress" if attempts[-1] == "running" else "completed", "conclusion": self.jobs[number][-1]["conclusion"],
        })
        return number

    def api(self, path):
        if path == "actions/workflows/desktop-arm64.yml/runs?branch=main&per_page=1":
            return {"workflow_runs": [run for run in self.runs if run["head_branch"] == "main"][:-2:-1]}
        if path.startswith("actions/workflows/desktop-arm64.yml/runs"):
            return {"workflow_runs": list(self.runs)}
        if path == "git/commits/HEAD":
            return {"tree": {"sha": self.HEAD_TREE}}
        if found := re.fullmatch(r"commits\?sha=main&per_page=(\d+)", path):
            return [{"sha": f"{tree}-sha", "commit": {"tree": {"sha": tree}}} for tree in self.commits[:int(found[1])]]
        if found := re.match(r"actions/runs/(\d+)/jobs", path):
            return {"jobs": self.jobs[int(found[1])]}
        if found := re.fullmatch(r"actions/runs/(\d+)", path):
            return next(run for run in self.runs if run["id"] == int(found[1]))
        return self.notes[int(re.fullmatch(r"check-runs/(\d+)/annotations", path)[1])]

    def call(self, function, *arguments):
        out = io.StringIO()
        with mock.patch.object(self.script, "api", self.api), contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = function(*arguments)
        return code, out.getvalue()

    def gate(self):
        return self.call(self.script.gate, "HEAD")

    def test_a_success_on_the_newest_commit_lets_merges_through(self):
        self.run_of("tree0", "success")
        self.assertEqual(self.gate()[0], 0)

    def test_a_real_failure_stops_merges_and_names_the_run(self):
        for name in ("failure", "timed_out"):
            with self.subTest(name):
                self.setUp()
                self.run_of("tree3", "success")
                number = self.run_of("tree2", name)
                self.run_of("tree1", "no runner")
                code, message = self.gate()
                self.assertEqual(code, 1)
                self.assertIn(f"https://run/{number}", message)

    def test_running_a_failure_again_does_not_open_the_gate_before_it_succeeds(self):
        self.run_of("tree1", "success")
        for later in (["running"], ["no runner"], ["stopped"]):
            with self.subTest(later):
                self.run_of("tree0", "failure", *later)
                self.assertEqual(self.gate()[0], 1)
                self.runs.pop()
        self.run_of("tree0", "failure", "success")
        self.assertEqual(self.gate()[0], 0)

    def test_the_pull_request_that_fixes_it_passes_with_its_own_success(self):
        self.run_of("tree0", "failure")
        self.run_of(self.HEAD_TREE, "success")
        self.assertEqual(self.gate()[0], 0)
        # マージすると、その tree が main の先頭になる。結果は tree につくので、ほかの PR もすぐ通る。
        self.commits.insert(0, self.HEAD_TREE)
        self.assertEqual(self.gate()[0], 0)

    def test_a_pull_request_that_is_known_to_fail_is_refused(self):
        self.run_of("tree0", "success")
        self.run_of(self.HEAD_TREE, "failure")
        self.assertEqual(self.gate()[0], 1)

    def test_missing_results_are_reported_and_stop_merges_only_at_the_limit(self):
        limit = self.script.LIMIT
        for missing, code in ((1, 0), (limit - 1, 0), (limit, 1)):
            with self.subTest(missing):
                self.setUp()
                for number in range(missing):
                    self.run_of(f"tree{number}", ["no runner", "stopped", "running"][number % 3])
                self.run_of(f"tree{missing}", "success")
                answer, message = self.gate()
                self.assertEqual(answer, code, message)
                self.assertIn("実行機なし", message)
                self.assertIn("rerun" if code else f": {missing} 個", message)

    def test_commits_without_any_run_count_as_missing(self):
        self.assertEqual(self.gate()[0], 1)

    def test_only_jobs_that_never_got_a_runner_are_run_again(self):
        for attempts, code, times in [
            (["no runner", "success"], 0, 1), (["success"], 0, 0), (["failure"], 1, 0), (["stopped"], 1, 0),
            (["no runner", "failure"], 1, 1), (["no runner"] * 20, 1, self.script.RERUNS),
        ]:
            with self.subTest(attempts[:2]):
                self.setUp()
                number = self.run_of("tree0", *attempts)
                every, shown = self.jobs[number], [1]
                every_conclusion = [job["conclusion"] for job in every]

                def show():
                    self.jobs[number] = [every[shown[0] - 1], {"name": "ci-ok", "conclusion": "failure", "status": "completed",
                                                               "steps": [1], "id": 1, "run_attempt": 1}]
                    self.runs[0]["conclusion"] = "success" if every_conclusion[shown[0] - 1] == "success" else "failure"

                def again(command, check):
                    self.assertEqual(command, ["gh", "run", "rerun", str(number), "--failed"])
                    shown[0] += 1
                    show()

                show()
                with mock.patch.object(self.script.subprocess, "run", again), mock.patch.object(self.script.time, "sleep") as sleep:
                    self.assertEqual(self.call(self.script.rerun, number)[0], code)
                self.assertEqual(shown[0] - 1, times)
                self.assertEqual(sleep.call_args_list.count(mock.call(self.script.PAUSE_SECONDS)), times)

    def rerun(self, number, meanwhile=lambda: None):
        """`rerun` の結果、言ったこと、走らせ直した回数。`meanwhile` は、待っているあいだに起きること。"""
        def pause(seconds):
            if seconds == self.script.PAUSE_SECONDS:
                meanwhile()

        with mock.patch.object(self.script.subprocess, "run") as again, mock.patch.object(self.script.time, "sleep", pause):
            code, message = self.call(self.script.rerun, number)
        return code, message, again.call_count

    def test_a_commit_that_main_has_left_behind_is_not_run_again(self):
        number = self.run_of("tree0", "no runner")
        merge = lambda: self.commits.insert(0, "next")
        for before, meanwhile in ((lambda: None, merge), (merge, lambda: self.fail("no need to wait"))):
            with self.subTest(before):
                self.commits = ["tree0", "tree1"]
                before()
                code, message, times = self.rerun(number, meanwhile)
                self.assertEqual((code, times), (0, 0), message)
                self.assertIn("新しい commit の検査", message)

    def test_the_runs_of_a_pull_request_do_not_depend_on_main(self):
        for other in ({"head_branch": "fix"}, {"path": ".github/workflows/ci.yml"}):
            with self.subTest(other):
                self.setUp()
                number = self.run_of("behind", "no runner")
                self.runs[0].update(other)
                self.assertEqual(self.rerun(number)[2], self.script.RERUNS)

    def test_a_cancelled_check_is_no_failure_once_a_newer_one_is_there(self):
        for name, newer, code in (("stopped", False, 1), ("stopped", True, 0), ("failure", True, 1)):
            with self.subTest(name=name, newer=newer):
                self.setUp()
                number = self.run_of("tree1", name)
                if newer:
                    self.run_of("tree0", "running")
                answer, message, times = self.rerun(number)
                self.assertEqual((answer, times), (code, 0), message)
                self.assertEqual("新しい commit の検査" in message, code == 0)

    def test_an_answer_that_cannot_be_read_refuses(self):
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "gh").write_text("#!/bin/sh\nexit 1\n")
            Path(directory, "gh").chmod(0o755)
            answer = subprocess.run(
                [ROOT / "scripts/ci-arm64.py", "gate", "HEAD"], env={**os.environ, "PATH": f"{directory}:{os.environ['PATH']}"},
                capture_output=True, text=True, check=False,
            )
        self.assertEqual(answer.returncode, 1)
        self.assertIn("確かめられません", answer.stderr)

    def test_the_merge_script_asks_before_it_merges(self):
        text = (ROOT / "scripts/merge-pr.sh").read_text(encoding="utf-8")
        ask, merge = text.index('/ci-arm64.py" gate "$head"\n'), text.index("\ngh pr merge ")
        self.assertLess(ask, merge)
        self.assertIn("\nset -eu\n", text[:ask])

    def test_the_job_checks_the_same_as_desktop_and_always_runs_after_a_merge(self):
        text = (ROOT / ".github/workflows/desktop-arm64.yml").read_text(encoding="utf-8")
        workflow = read_workflow(text)
        jobs = read_workflow((ROOT / CI).read_text(encoding="utf-8"))["jobs"]
        desktop = jobs["desktop"]
        self.assertEqual(
            workflow["jobs"],
            {self.script.JOB: {
                "runs-on": "macos-latest", "timeout-minutes": desktop["timeout-minutes"],
                "steps": [*desktop["steps"], jobs["bench"]["steps"][-1],
                          {"name": "links", "run": "scripts/check.sh desktop-links"}],
            }},
            "desktop-arm64.yml の手順は、ci.yml の desktop のものに、bench の計測と、コメントのリンク (links) を続けたものにしてください。時間の上限も同じに。",
        )
        # YAML の `on` は、読むと true になる。
        self.assertEqual(workflow["true"], {"push": {"branches": ["main"]}, "workflow_dispatch": None})
        self.assertIs(workflow["concurrency"]["cancel-in-progress"], False, "次のマージで打ち切ると、結果が出なくなります。")
        self.assertEqual(workflow["permissions"], {"contents": "read"})


def fixed_cases(source):
    """ランダムなテストの数を、aoto_cases::usual を通さずに決めているところ。夜の実行で、そこだけ増えない。"""
    source = re.sub(r"//[^\n]*", "", source)
    if "proptest" not in source:
        return []
    direct = r"\bwith_cases\s*\(|\bConfig\s*\{[^{}]*\bcases\b|\bConfig::default\b|\bTestRunner::default\b"
    found = [found[0] for found in re.finditer(direct.replace(r"\bConfig", r"\b(?:Proptest)?Config"), source)]
    bare = re.finditer(r"\bproptest!\s*[({](?!\s*#!\[proptest_config\()", source)
    return found + [own[0] for own in bare]


def own_floors(source):
    """毎回違う例で回したあと、当たった回数を、aoto_cases::met を通さずに比べているところ。落ちたとき、性質が破れたのと見分けがつかない。"""
    found = []
    source = re.sub(r"//[^\n]*", "", source)
    for body in re.finditer(r"^( *)(?:pub(?:\([^)]*\))? )?fn \w+[^\n]*\{\n(.*?)^\1\}$", source, re.M | re.S):
        # 中の閉包の assert は、例ごとのもの。整形された関数のいちばん外の段だけを見る。
        outside = rf"^{body[1]}    (?:debug_)?assert!\(.*?\);$|^{body[1]}    for [^\n]*\{{\n.*?^{body[1]}    \}}$"
        begun = body[2].find("TestRunner::new(")
        if begun < 0:
            continue
        for own in re.finditer(outside, body[2][begun:], re.M | re.S):
            if "assert!" in own[0] and re.search(r"\s(?:[<>]=?)\s", own[0]):
                found.append(" ".join(own[0].split()))
    return found


class Cases(unittest.TestCase):
    def test_what_random_examples_met_is_counted_in_one_place(self):
        found = []
        for folder in ("crates", "apps/desktop/src-tauri"):
            for path in sorted((ROOT / folder).rglob("*.rs")):
                inside = path.relative_to(ROOT)
                if "target" not in inside.parts:
                    found += [f"{inside}: {own}" for own in own_floors(path.read_text(encoding="utf-8"))]
        self.assertEqual(
            found,
            [],
            "毎回違う例が場面に当たった回数は、`aoto_cases::met([(場面, 回数, 下限)])` で確かめてください。"
            "足りずに落ちたとき、性質が破れたのではないことと、直し方を言います",
        )

    def test_each_floor_of_ones_own_is_found(self):
        run = "fn own() {\n    let mut runner = TestRunner::new(aoto_cases::usual(9));\n    runner.run(&x, |x| {\n        assert!(x > 1);\n        Ok(())\n    });\n%s\n}\n"
        for wrong in (
            "    assert!(met.get() > 5);",
            "    assert!(met.iter().all(|own| *own >= 5), \"{met:?}\");",
            "    assert!(\n        few * 50 <= all,\n        \"few\"\n    );",
            "    for what in wanted {\n        assert!(met[what] > 5);\n    }",
        ):
            self.assertEqual(len(own_floors(run % wrong)), 1, wrong)
            self.assertEqual(own_floors((run % wrong).replace("::new(aoto_cases::usual(9))", "::deterministic()")), [], wrong)
        for right in ("    aoto_cases::met([(\"a\", met.get(), 5)]);", "    assert!(found.is_empty(), \"{found:?}\");", ""):
            self.assertEqual(own_floors(run % right), [], right)

    def test_every_random_test_takes_its_number_from_one_place(self):
        found = []
        for folder in ("crates", "apps/desktop/src-tauri"):
            for path in sorted((ROOT / folder).rglob("*.rs")):
                inside = path.relative_to(ROOT)
                if "target" in inside.parts or "aoto-cases" in inside.parts:
                    continue
                found += [f"{inside}: {own}" for own in fixed_cases(path.read_text(encoding="utf-8"))]
        self.assertEqual(
            found,
            [],
            "数を直に決めると、夜の実行で増えません。`#![proptest_config(aoto_cases::usual(96))]` か、"
            "`Config { max_shrink_iters: 300, ..aoto_cases::usual(96) }` と書いてください (普段の proptest の数は 256)",
        )

    def test_each_way_round_that_place_is_found(self):
        head = "use proptest::prelude::*;\n"
        for wrong in (
            "#![proptest_config(ProptestConfig::with_cases(9))]",
            "let own = Config::with_cases (9);",
            "ProptestConfig { cases: 9, ..aoto_cases::usual(9) }",
            "Config {\n    max_shrink_iters: 3,\n    cases,\n}",
            "ProptestConfig { max_shrink_iters: 3, ..ProptestConfig::default() }",
            "TestRunner::new(Config::default())",
            "let mut runner = TestRunner::default();",
            "proptest! {\n    // 数を書いていない\n    #[test]\n    fn own(x: u8) {}\n}",
            "proptest!(|(x: u8)| {});",
        ):
            self.assertNotEqual(fixed_cases(head + wrong), [], wrong)
        for right in (
            "proptest! {\n    // なぜ 9 か\n    #![proptest_config(aoto_cases::usual(9))]\n}",
            "proptest! {\n    #![proptest_config(ProptestConfig { max_shrink_iters: 3, ..aoto_cases::usual(9) })]\n}",
            "TestRunner::new(aoto_cases::usual(9)); TestRunner::deterministic();",
            "// with_cases(9) は使わない",
        ):
            self.assertEqual(fixed_cases(head + right), [], right)


class Workarounds(unittest.TestCase):
    def test_the_silenced_assertions_of_coremidi_are_looked_at_again_when_it_changes(self):
        lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        version = re.search(r'name = "coremidi"\nversion = "([^"]+)"', lock)[1]
        self.assertEqual(
            version, "0.9.2",
            "coremidi の版が変わりました。Cargo.toml の [profile.dev.package.coremidi] を消して、Intel の desktop ジョブ "
            "(midi_devices::tests::each_packet_keeps_its_own_time) が通るなら、消したままにして、このテストも消してください (#245)。"
            "まだ落ちるなら、戻して、ここの版を上げてください。",
        )


class GenTypes(unittest.TestCase):
    """型を作り直しているあいだも、フロントエンドの検査が読むフォルダは欠けない (scripts/gen-types.sh)。"""

    def generate(self, home, cargo):
        Path(home, "scripts").mkdir(exist_ok=True)
        Path(home, "scripts/gen-types.sh").write_text((ROOT / "scripts/gen-types.sh").read_text(encoding="utf-8"))
        tools = Path(home, "tools")
        tools.mkdir(exist_ok=True)
        Path(tools, "cargo").write_text(f"#!/bin/sh\nset -eu\nnow='{home}/apps/desktop/src/bindings'\n{cargo}")
        Path(tools, "cargo").chmod(0o755)
        return subprocess.run(
            ["sh", Path(home, "scripts/gen-types.sh")], capture_output=True, text=True,
            env={**os.environ, "PATH": f"{tools}:{os.environ['PATH']}"},
        )

    def test_only_what_differs_is_replaced_and_nothing_is_missing_meanwhile(self):
        with tempfile.TemporaryDirectory() as home:
            bindings = Path(home, "apps/desktop/src/bindings")
            bindings.mkdir(parents=True)
            for name in ["Same", "Changed", "Gone"]:
                Path(bindings, f"{name}.ts").write_text("old\n")
            same = Path(bindings, "Same.ts").stat()
            done = self.generate(home, """
[ "$(cat "$now/Same.ts" "$now/Changed.ts" "$now/Gone.ts" | grep -c old)" = 3 ]
echo old > "$TS_RS_EXPORT_DIR/Same.ts"
echo new > "$TS_RS_EXPORT_DIR/Changed.ts"
echo new > "$TS_RS_EXPORT_DIR/New.ts"
echo table > "$TS_RS_EXPORT_DIR/TABLE.ts"
""")
            self.assertEqual(done.returncode, 0, done.stderr)
            found = {path.name: path.read_text() for path in bindings.iterdir()}
            index = found.pop("index.ts")
            self.assertEqual(found, {"Same.ts": "old\n", "Changed.ts": "new\n", "New.ts": "new\n", "TABLE.ts": "table\n"})
            self.assertEqual(re.findall(r"\{ (\w+) \}", index), ["Changed", "New", "Same"])
            now = Path(bindings, "Same.ts").stat()
            self.assertEqual((now.st_ino, now.st_mtime_ns), (same.st_ino, same.st_mtime_ns))
            self.assertEqual(list(Path(home, "target").iterdir()), [], "作りかけを残さない")

    def test_a_failure_leaves_the_types_as_they_are(self):
        with tempfile.TemporaryDirectory() as home:
            bindings = Path(home, "apps/desktop/src/bindings")
            bindings.mkdir(parents=True)
            Path(bindings, "Same.ts").write_text("old\n")
            done = self.generate(home, 'echo half > "$TS_RS_EXPORT_DIR/Same.ts"\nexit 1\n')
            self.assertNotEqual(done.returncode, 0)
            self.assertEqual([path.read_text() for path in bindings.iterdir()], ["old\n"])
            # 同時に動かすものの、どれか 1 つだけが落ちても。
            for one in ("--lib", "--test engine_tables", "--bin aoto"):
                done = self.generate(home, f"""
echo half > "$TS_RS_EXPORT_DIR/Same.ts"
case "$*" in (*--no-run*) ;; (*"{one}"*export_bindings) exit 1 ;; esac
""")
                self.assertNotEqual(done.returncode, 0, one)
                self.assertEqual([path.read_text() for path in bindings.iterdir()], ["old\n"], one)
                self.assertEqual(list(Path(home, "target").iterdir()), [], "作りかけを残さない")

    def test_every_export_is_in_a_test_that_the_script_runs(self):
        found = []
        for path in sorted([*ROOT.glob("crates/**/*.rs"), *ROOT.glob("apps/desktop/src-tauri/**/*.rs")]):
            inside = path.relative_to(ROOT)
            if "target" not in inside.parts and re.search(r"\bts\([^()]*\bexport\b|\bfn export_bindings", path.read_text(encoding="utf-8")):
                found.append(str(inside))
        self.assertGreater(len(found), 50)
        self.assertEqual(
            self.unreached(found), [],
            "scripts/gen-types.sh が動かさないところに、書き出すものがあります。そのままでは、生成されません。types か tables に、"
            "クレートと実行ファイルの名前を足してください",
        )
        for wrong in ("crates/aoto-core/tests/own.rs", "crates/aoto-engine/src/own.rs", "crates/aoto-harness/src/lib.rs",
                      "crates/aoto-cli/tests/protocol.rs", "crates/aoto-ipc/tests/own/main.rs", "apps/desktop/src-tauri/src/own.rs"):
            self.assertEqual(self.unreached([wrong]), [wrong])

    def unreached(self, files):
        script = re.sub(r"(?m)^\s*#.*$", "", (ROOT / "scripts/gen-types.sh").read_text(encoding="utf-8"))
        # 関数ごとに、その中身と、書き出すときの呼び方。
        calls = [
            f"{body} {told} "
            for name, body in re.findall(r"(?m)^(\w+)\(\) \{ cargo test (.*) \"\$@\"; \}$", script)
            for told in re.findall(rf"(?m)^{name} (.*)export_bindings", script)
        ]

        def reached(file):
            home, kind, name = re.fullmatch(r"(?:crates|apps/desktop)/([^/]+)/(src|tests)/([^/]+).*", file).groups()
            binary = f"--test {name[:-3] if name.endswith('.rs') else name} "
            if kind == "src":
                binary = "--bin aoto " if home == "aoto-cli" else "--lib "
            return any(f"-p {home} " in call and binary in call for call in calls)

        return [file for file in files if not reached(file)]


class ReleaseTests(unittest.TestCase):
    def test_watching_allocations_works_in_a_release_build_too(self):
        """既定の機能 `disable_release` は、リリースビルドから `AllocDisabler` を消し、テストのビルドを落とす (#251)。"""
        found = 0
        for manifest in [*ROOT.glob("crates/*/Cargo.toml"), ROOT / "apps/desktop/src-tauri/Cargo.toml"]:
            for line in re.findall(r"^assert_no_alloc\b.*$", manifest.read_text(encoding="utf-8"), re.M):
                found += 1
                self.assertEqual(
                    line, 'assert_no_alloc = { version = "1", default-features = false }',
                    f"{manifest.relative_to(ROOT)}: default-features = false にしてください。1 つでも既定のままだと、"
                    "`cargo test --release` の、確保を見張るテストがビルドできません (#251)。",
                )
        self.assertGreater(found, 0)


class Unoptimised(unittest.TestCase):
    """確保を見張るテストと、それが見張るクレートは、どの動かし方でも最適化しない (#247)。"""

    WHY = "最適化は使わない Box の確保を消すので、音声の経路の違反を見逃します (#247 で測りました)。"

    def test_every_test_that_watches_allocations_is_listed(self):
        config = (ROOT / ".config/nextest.toml").read_text(encoding="utf-8")
        watch, rest = re.findall(r"default-filter = '''\n(.*?)\n'''", config, re.S)
        self.assertEqual(rest, f"not (\n{watch}\n)", "profile.fast は、profile.watch の残り全部にしてください。")
        self.assertIn(self.UNIT, watch, f"profile.watch に {self.UNIT} が要ります (見張る単体テスト)。{self.WHY}")
        self.assertIn(self.STACK, watch, "profile.watch に、スタックを決めて動かすテストが要ります。最適化すると、あふれるのが見えません。")
        binaries, problems = self.watching(ROOT / "crates")
        self.assertFalse(problems, "\n" + "\n".join(problems))
        self.assertEqual(set(re.findall(r"binary_id\(.*?\)", watch)), binaries, f"profile.watch と合いません。{self.WHY}")

    # 見張る単体テストは、モジュールの名前で選ぶ。
    UNIT = "test(/(^|::)no_alloc::/)"

    # スタックの大きさを決めて動かすテストは、名前の終わりで選ぶ。
    STACK = "test(/_in_a_small_stack$/)"

    def test_every_test_with_its_own_stack_is_run_without_optimising(self):
        found = 0
        for path in sorted((ROOT / "crates").glob("**/*.rs")):
            functions = re.split(r"\bfn (?=\w+)", path.read_text(encoding="utf-8"))[1:]
            for name in (re.match(r"\w+", body)[0] for body in functions if ".stack_size(" in body):
                found += 1
                self.assertRegex(
                    name, r"_in_a_small_stack$",
                    f"{path.relative_to(ROOT)} の {name} は、スタックの大きさを決めて動かします。名前を _in_a_small_stack で終えてください: "
                    "最適化しないで動くのは、その名前のテストだけです (.config/nextest.toml)。",
                )
        self.assertGreater(found, 1)

    def watching(self, crates):
        """見張るテストのバイナリ (`tests/`) と、置き場所か見張り役を直すべきファイル。"""
        allocator, problems, used, armed = "#[global_allocator]", [], {}, set()
        for path in sorted(crates.glob("**/*.rs")):
            text, (crate, *inner) = path.read_text(encoding="utf-8"), path.relative_to(crates).parts
            if allocator not in text and not re.search(r"\bassert_no_alloc::|\bGlobalAlloc\b", text):
                continue
            unit = inner[0] == "src"
            binary = f"{crate}/src" if unit else f"binary_id({crate}::{inner[1].removesuffix('.rs')})"
            used.setdefault(binary, f"crates/{path.relative_to(crates)}")
            if allocator in text:
                armed.add(binary)
            if unit and "no_alloc" not in path.with_suffix("").parts:
                problems.append(
                    f"crates/{path.relative_to(crates)} は確保を見張っています。見張るテストを子のモジュール"
                    f" {path.with_suffix('').name}/no_alloc.rs に移し、`mod no_alloc;` を書いてください"
                    f" (.config/nextest.toml は変えなくてよい)。{self.WHY}"
                )
        for binary in sorted(used.keys() - armed):
            problems.append(
                f"{used[binary]} の assert_no_alloc は、何も見張っていません。{binary} に"
                f" `{allocator} static ALLOCATOR: AllocDisabler = AllocDisabler;` を 1 つ置いてください。"
            )
        return {binary for binary in armed if not binary.endswith("/src")}, problems

    def test_a_watching_test_is_found_wherever_it_is(self):
        guard, use = "#[global_allocator]\nstatic A: AllocDisabler = AllocDisabler;\n", "use assert_no_alloc::assert_no_alloc;\n"
        for files, binaries, problems in [
            ({"x/tests/a.rs": guard + use, "x/tests/b.rs": "// assert_no_alloc\n"}, {"binary_id(x::a)"}, []),
            ({"x/tests/a.rs": use}, set(), ["何も見張っていません"]),
            ({"x/tests/a/main.rs": guard, "x/tests/a/b.rs": use}, {"binary_id(x::a)"}, []),
            ({"x/src/no_alloc.rs": guard, "x/src/a/no_alloc.rs": use, "x/src/no_alloc/b.rs": use}, set(), []),
            ({"x/src/a/no_alloc.rs": use}, set(), ["何も見張っていません"]),
            ({"x/src/no_alloc.rs": guard, "x/src/a_tests.rs": use}, set(), ["a_tests/no_alloc.rs に移し"]),
            ({"x/src/a.rs": "unsafe impl GlobalAlloc for A {}\n" + guard}, set(), ["a/no_alloc.rs に移し"]),
            ({"x/src/no_alloc.rs": guard, "y/src/no_alloc.rs": use}, set(), ["y/src に"]),
        ]:
            with self.subTest(files), tempfile.TemporaryDirectory() as directory:
                for name, text in files.items():
                    Path(directory, name).parent.mkdir(parents=True, exist_ok=True)
                    Path(directory, name).write_text(text, encoding="utf-8")
                found = self.watching(Path(directory))
                self.assertEqual((found[0], len(found[1])), (binaries, len(problems)), found[1])
                for message, part in zip(found[1], problems):
                    self.assertIn(part, message)

    # 検査を切ってよい、よそのクレート。理由は Cargo.toml のそれぞれの項に書く。
    OTHERS = ("profile.dev.package.proptest", "profile.dev.package.coremidi")

    def test_no_setting_optimises_the_checked_build(self):
        manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        for name, body in re.findall(r"^\[(profile\.[^\]]+)\]\n(.*?)(?=^\[|\Z)", manifest, re.S | re.M):
            kind = name.split(".")[1]
            if kind in ("dev", "test"):
                self.assertNotIn("opt-level", body, f"Cargo.toml の [{name}]: {self.WHY}")
            self.assertTrue(
                name in self.OTHERS or not re.search("debug-assertions|overflow-checks", body),
                f"Cargo.toml の [{name}]: debug_assert と桁あふれの検査は、aoto のコードで切らないでください。",
            )
        self.assertNotIn("CARGO_PROFILE", (ROOT / CI).read_text(encoding="utf-8"), self.WHY)
        self.assertFalse([*ROOT.glob(".cargo/config*")], f"最適化の段を変えていないことを確かめてください。{self.WHY}")

    def test_only_the_rest_is_run_optimised(self):
        # 本物の代わりに、呼ばれ方を書き留める cargo を置いて、scripts/check.sh を動かす。
        for name in (["test"], ["test:1/3"], ["test:2/3"], ["fast", "-p", "aoto-engine"]):
            with self.subTest(name), tempfile.TemporaryDirectory() as directory:
                log = Path(directory, "log")
                for tool, answer in {"cargo": 'echo "$CARGO_PROFILE_DEV_OPT_LEVEL cargo $*" >>"$LOG"; echo one', "python3": ":"}.items():
                    Path(directory, tool).write_text(f"#!/bin/sh\n{answer}\n")
                    Path(directory, tool).chmod(0o755)
                env = {key: value for key, value in os.environ.items() if not key.startswith("CARGO_PROFILE")}
                subprocess.run(
                    [ROOT / "scripts/check.sh", *name], check=True, capture_output=True,
                    env={**env, "LOG": str(log), "PATH": f"{directory}:{os.environ['PATH']}"},
                )
                runs = [line for line in log.read_text().splitlines() if " nextest run " in line]
                self.assertTrue(runs)
                for line in runs:
                    self.assertEqual(line[:7], " cargo ", f"最適化の段を環境変数で変えないでください。{self.WHY}")
                    self.assertEqual("--cargo-profile" in line, "--profile fast" in line, f"{line}\n{self.WHY}")
                if name[0] == "fast":
                    self.assertTrue(any("--profile watch" in line for line in runs), "見張るテストも動かしてください。")


class Desktop(unittest.TestCase):
    def test_every_test_of_the_app_is_in_its_binary(self):
        # scripts/check.sh desktop は `--bin aoto-desktop` で選ぶ。ほかの置き場のテストは、動かないまま緑になる。
        app = ROOT / "apps/desktop/src-tauri"
        self.assertEqual(
            [str(path.relative_to(ROOT)) for path in (app / "tests", app / "src/lib.rs", app / "src/bin", app / "examples") if path.exists()], [],
            "アプリ本体に、src/main.rs のほかの置き場を足すなら、scripts/check.sh の desktop の cargo test でも選んでください。",
        )
        self.assertIn(
            "cargo test -p aoto-desktop -p aoto-harness --bin aoto-desktop --test migrated_audio",
            (ROOT / "scripts/check.sh").read_text(encoding="utf-8"),
        )


class DesktopTypes(unittest.TestCase):
    """push の前に、Rust を変えたブランチでは、アプリ本体の clippy がテストまで動く。比べる main が分からないときも動く。"""

    def cargo_runs(self, system, diff):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory, "log")
            log.touch()
            for tool, answer in {"cargo": 'echo "$*" >>"$LOG"', "uname": f"echo {system}", "git": f"exit {diff}"}.items():
                Path(directory, tool).write_text(f"#!/bin/sh\n{answer}\n")
                Path(directory, tool).chmod(0o755)
            env = {**os.environ, "LOG": str(log), "PATH": f"{directory}:{os.environ['PATH']}"}
            subprocess.run([ROOT / "scripts/check.sh", "desktop-types"], check=True, capture_output=True, env=env)
            return log.read_text().splitlines()

    def test_it_runs_when_rust_changed_and_says_nothing_elsewhere(self):
        check = ["clippy -p aoto-desktop --all-targets --locked -- -D warnings"]
        for system, diff, runs in (("Darwin", 1, check), ("Darwin", 128, check), ("Darwin", 0, []), ("Linux", 1, [])):
            with self.subTest(system=system, diff=diff):
                self.assertEqual(self.cargo_runs(system, diff), runs)

    def test_the_hook_calls_it(self):
        self.assertIn("fmt clippy desktop-types", (ROOT / ".githooks/pre-push").read_text())


class ConflictMarks(unittest.TestCase):
    """マージの衝突の印が残ったファイルは、文書でも、コミットする前でも見つかる。"""

    SCRIPT = ROOT / "scripts/check-conflict-marks.sh"

    def check(self, text, *args, staged=None):
        with tempfile.TemporaryDirectory() as directory:
            def git(*command):
                subprocess.run(["git", *command], cwd=directory, check=True, capture_output=True)

            git("init", "-q")
            note = Path(directory, "note.md")
            note.write_text(text if staged is None else staged, encoding="utf-8")
            git("add", "note.md")
            note.write_text(text, encoding="utf-8")
            return subprocess.run([self.SCRIPT, *args], cwd=directory, capture_output=True, text=True)

    def test_every_mark_that_a_merge_leaves_is_found_with_its_place(self):
        for mark in ("<" * 7 + " HEAD", "|" * 7 + " 5238421", ">" * 7 + " 5238421 (Title)", "<" * 7):
            answer = self.check(f"前\n{mark}\n後\n")
            self.assertEqual(answer.returncode, 1, mark)
            self.assertIn("note.md:2:", answer.stderr)

    def test_headings_quotes_and_longer_lines_are_not_marks(self):
        answer = self.check("見出し\n" + "=" * 7 + "\n" + "<" * 8 + "\n 字下げ " + "<" * 7 + " HEAD\n> > 引用\n")
        self.assertEqual((answer.returncode, answer.stderr), (0, ""))

    def test_before_a_commit_what_is_staged_counts(self):
        mark = "<" * 7 + " HEAD\n"
        self.assertEqual(self.check("直した\n", "--cached", staged=mark).returncode, 1)
        self.assertEqual(self.check(mark, "--cached", staged="直した\n").returncode, 0)


class Bits(unittest.TestCase):
    """音のビットの記録は、落ちたジョブのログから取る。どのジョブに出た行でもよい: テストを足すと、test の組は移る。"""

    HOME = "# 説明\nmacos-aarch64 kick 00000000000000aa\nmacos-aarch64 hats 00000000000000bb\n"
    KICKS = "linux-x86_64 kick 00000000000000aa\nmacos-x86_64 kick 00000000000000aa\n"

    @staticmethod
    def rows(job, platform, **bits):
        head = f"{job}\tUNKNOWN STEP\t2026-12-29T16:55:19.2233060Z"
        return "".join(f"{head}     {platform} {name} {value}\n" for name, value in bits.items())

    def take(self, log):
        with tempfile.TemporaryDirectory() as directory:
            bits = Path(directory, "bits.txt")
            bits.write_text(self.HOME + self.KICKS, encoding="utf-8")
            answer = subprocess.run(
                ["python3", ROOT / "scripts/ci-bits.py", bits], input=log, capture_output=True, text=True
            )
            return answer, bits.read_text(encoding="utf-8")

    def test_the_rows_are_found_in_whichever_job_they_are(self):
        both = {"kick": "00000000000000aa", "hats": "00000000000000cc"}
        for shard in ("1/4", "2/4", "3/4", "4/4"):
            with self.subTest(shard=shard):
                log = "ci-ok\tRun\t落ちた\n" + self.rows("desktop", "macos-x86_64", **both)
                answer, bits = self.take(log + self.rows(f"test ({shard})", "linux-x86_64", **both))
                self.assertEqual(answer.returncode, 0, answer.stderr)
                self.assertEqual(
                    bits,
                    self.HOME
                    + "linux-x86_64 kick 00000000000000aa\nlinux-x86_64 hats 00000000000000cc\n"
                    + "macos-x86_64 kick 00000000000000aa\nmacos-x86_64 hats 00000000000000cc\n",
                )

    def test_a_platform_whose_job_has_not_ended_is_named(self):
        answer, bits = self.take(self.rows("test (3/4)", "linux-x86_64", kick="0" * 16, hats="1" * 16))
        self.assertEqual(answer.returncode, 1)
        self.assertIn("macos-x86_64", answer.stderr)
        self.assertIn(f"linux-x86_64 hats {'1' * 16}", bits)

    def test_a_cut_or_contradicting_log_changes_nothing(self):
        cut = self.rows("test (3/4)", "linux-x86_64", hats="1" * 16)
        two = self.rows("test (3/4)", "linux-x86_64", kick="0" * 16, hats="1" * 16)
        for log in (cut, two + self.rows("test (4/4)", "linux-x86_64", hats="2" * 16)):
            answer, bits = self.take(log)
            self.assertEqual((answer.returncode, bits), (1, self.HOME + self.KICKS))

    def test_no_message_names_a_shard(self):
        for path in (
            "scripts/ci-bits.py",
            "scripts/update-golden.sh",
            "crates/aoto-harness/tests/migrated_audio.rs",
            "crates/aoto-harness/tests/migrated/bits.txt",
        ):
            self.assertNotRegex((ROOT / path).read_text(encoding="utf-8"), r"test \(\d/\d\)", path)


if __name__ == "__main__":
    unittest.main()
