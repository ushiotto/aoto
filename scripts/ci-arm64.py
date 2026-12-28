#!/usr/bin/env python3
"""マージのあとに Apple シリコンで動かす検査 (.github/workflows/desktop-arm64.yml) の結果を読む。

  scripts/ci-arm64.py gate <commit>   この commit をマージしてよいか (scripts/merge-pr.sh が呼ぶ)
  scripts/ci-arm64.py rerun [実行]    実行機が取れなかったジョブを、間を置いて走らせ直す (既定は main の最新の arm64 の実行。
                                      ci.yml の実行の番号も渡せる)

gate は、main を新しいほうから見て、最初に見つかった結果で決める:
  - 成功: マージしてよい
  - 本当の失敗: 断る。直す PR は、自分の先頭の commit で arm64 が通っていれば通す
  - 結果なし (実行機が取れなかった、待っている、打ち切られた): 数えて、もっと古い commit を見る。LIMIT 個続いたら断る

結果は、commit ではなく中身 (git の tree) につく: main を含む PR の先頭と、それを squash マージした commit は、同じ tree になる。
"""
import json
import subprocess
import sys
import time

WORKFLOW = "desktop-arm64.yml"
JOB = "desktop-arm64"
NO_RUNNER = "not acquired by Runner"
# 結果のない commit が続いてよい数。3 回に 1 回取れないとして、10 回続けて取れないことは、まずない (6 万分の 1)。届いたら、
# たまたまではなく、確かめられない状態が続いている。10 個なら、壊れていても、二分探索の 4 回で犯人が分かる。
LIMIT = 10
RERUNS = 5
PAUSE_SECONDS = 300
POLL_SECONDS = 60


def api(path):
    answer = subprocess.run(["gh", "api", f"repos/{{owner}}/{{repo}}/{path}"], stdout=subprocess.PIPE, text=True, check=True)
    return json.loads(answer.stdout)


def lost(job):
    """実行機が取れずに終わったジョブか。人が止めたものもステップがないので、GitHub の注記で見分ける。"""
    if job["status"] != "completed" or job["steps"] or job["conclusion"] not in ("cancelled", "failure"):
        return False
    return any(NO_RUNNER in (note["message"] or "") for note in api(f"check-runs/{job['id']}/annotations"))


def outcome(run):
    """実行 1 つの結果: ok / failed / 結果のない理由。走らせ直しているあいだは、前の試行の結果が残る。"""
    jobs = [job for job in api(f"actions/runs/{run['id']}/jobs?filter=all&per_page=100")["jobs"] if job["name"] == JOB]
    jobs.sort(key=lambda job: job["run_attempt"], reverse=True)
    for job in jobs:
        if job["conclusion"] == "success":
            return "ok"
        if job["status"] == "completed" and job["conclusion"] != "cancelled" and not lost(job):
            return "failed"
    if run["status"] != "completed":
        return "待っているか実行中"
    return "実行機なし" if any(lost(job) for job in jobs) else "打ち切り"


def result(tree, runs):
    """この tree の結果と、その実行。いちばん新しい、決まった結果を採る。"""
    missing = ("実行なし", None)
    for run in runs:
        if (run["head_commit"] or {}).get("tree_id") != tree:
            continue
        answer = outcome(run)
        if answer in ("ok", "failed"):
            return answer, run
        if missing[1] is None:
            missing = (answer, run)
    return missing


def gate(head):
    runs = api(f"actions/workflows/{WORKFLOW}/runs?per_page=100")["workflow_runs"]
    runs.sort(key=lambda run: run["id"], reverse=True)
    answer, run = result(api(f"git/commits/{head}")["tree"]["sha"], runs)
    if answer == "ok":
        print(f"arm64: この PR の先頭 ({head}) で成功しています: {run['html_url']}")
        return 0
    if answer == "failed":
        print(f"error: この PR の先頭 ({head}) は、Apple シリコンの検査で落ちています: {run['html_url']}", file=sys.stderr)
        return 1

    missing = []
    for commit in api(f"commits?sha=main&per_page={LIMIT}"):
        answer, run = result(commit["commit"]["tree"]["sha"], runs)
        if answer == "ok":
            print(f"arm64: main の {commit['sha'][:8]} で成功しています。そのあとの結果のない commit: {len(missing)} 個 (上限 {LIMIT})")
            print(*(f"  {line}" for line in missing), sep="\n", end="\n" if missing else "")
            return 0
        if answer == "failed":
            print(f"""error: main の {commit['sha'][:8]} が、Apple シリコンの検査で落ちています。直るまでマージしません。
  落ちた実行: {run['html_url']}
直す PR は、自分の先頭の commit で同じ検査が通ればマージできます (いまの main を含めてから):
  gh workflow run {WORKFLOW} --ref <ブランチ>
変更のせいではなく実行機の不調なら、その実行をやり直してください: gh run rerun {run['id']} --failed""", file=sys.stderr)
            return 1
        missing.append(f"{commit['sha'][:8]} {answer}" + (f" {run['html_url']}" if run else ""))
    print(f"error: main の新しいほうから {len(missing)} 個の commit に、Apple シリコンの検査の結果がありません (上限 {LIMIT})。",
          *(f"  {line}" for line in missing),
          "最新の実行を走らせ直して、成功してからマージしてください: scripts/ci-arm64.py rerun", sep="\n", file=sys.stderr)
    return 1


def rerun(run_id):
    if run_id is None:
        runs = api(f"actions/workflows/{WORKFLOW}/runs?branch=main&per_page=1")["workflow_runs"]
        if not runs:
            print(f"error: main に {WORKFLOW} の実行がありません。", file=sys.stderr)
            return 1
        run_id = runs[0]["id"]
    for attempt in range(RERUNS + 1):
        while (run := api(f"actions/runs/{run_id}"))["status"] != "completed":
            time.sleep(POLL_SECONDS)
        if run["conclusion"] == "success":
            print(f"ok: {run['html_url']}")
            return 0
        jobs = api(f"actions/runs/{run_id}/jobs?filter=latest&per_page=100")["jobs"]
        # ci-ok は、ほかのジョブの結果をまとめるだけなので、数えない。
        bad = [job for job in jobs if job["conclusion"] not in ("success", "skipped") and job["name"] != "ci-ok"]
        others = [f"{job['name']} ({job['conclusion']})" for job in bad if not lost(job)]
        if others or not bad:
            print(f"error: 実行機のせいではないので、走らせ直しません: {', '.join(others) or run['conclusion']} {run['html_url']}",
                  file=sys.stderr)
            return 1
        names = ", ".join(job["name"] for job in bad)
        if attempt == RERUNS:
            print(f"error: {RERUNS} 回走らせ直しても、実行機が取れませんでした: {names} {run['html_url']}", file=sys.stderr)
            return 1
        print(f"実行機が取れませんでした: {names}。{PAUSE_SECONDS} 秒待って走らせ直します ({attempt + 1}/{RERUNS})", flush=True)
        time.sleep(PAUSE_SECONDS)
        subprocess.run(["gh", "run", "rerun", str(run_id), "--failed"], check=True)
        # 走らせ直した実行が「終わっていない」と見えるまで、少しかかる。
        time.sleep(POLL_SECONDS)
    return 1


def main(arguments):
    if len(arguments) == 2 and arguments[0] == "gate":
        return gate(arguments[1])
    if arguments[:1] == ["rerun"] and len(arguments) <= 2:
        return rerun(arguments[1] if len(arguments) == 2 else None)
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (subprocess.CalledProcessError, KeyError, ValueError) as error:
        print(f"error: Apple シリコンの検査の結果を確かめられません (GitHub の答え: {error!r})。", file=sys.stderr)
        sys.exit(1)
