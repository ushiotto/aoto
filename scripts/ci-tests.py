#!/usr/bin/env python3
"""テストを組に分け、分けて動かしたテストに漏れがないかを調べる (scripts/check.sh test:<番号>/<数> と、CI の test-complete ジョブ)。

  scripts/ci-tests.py split <番号>/<数>                         この組 (2 組めから) で動かすテストを、nextest の -E に渡す式で 1 行ずつ
  scripts/ci-tests.py record <番号>/<数> <出力> watch|fast [--doc]  この組で動いたテストと、全部の一覧を書き留める
                                                                 (watch・fast は nextest の profile。--doc: 文書のテストもこの組で動かした)
  scripts/ci-tests.py check <ディレクトリ>                       全部の組の記録を合わせて、全部の一覧と比べる
  scripts/ci-tests.py renew [<CI の実行の番号>]                  かかる秒 (scripts/ci-seconds.json) を、その実行のものに書き直す
                                                                 (番号がなければ、main で最後に通ったもの)

組は、前に測った秒がそろうように分ける。秒はコミットしてあるので、同じ commit なら、どの組が計算しても同じ分け方になる。
秒が古くても、載っていないテストがあっても、遅くなるだけで、漏れはしない (載っていないものは、中央値とみなす)。

動いたテストは nextest が書いた JUnit の結果から、全部の一覧は `cargo nextest list` (組に分けないもの) から取る。
組の分け方 (CI の matrix や split) を信じずに、実際に動いたものを数える。
"""
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ElementTree
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SECONDS = ROOT / "scripts/ci-seconds.json"
PORTABLE = ["--workspace", "--exclude", "aoto-desktop", "--locked"]
# 1 つのテストにかけてよい秒 (CI の実行機で)。組は、いちばん長いテストより短くならない。
# 遅い実行機でたまたま落ちないように、いちばん長いテストの 2 倍はとる。
LIMIT = 150
# 秒を書き留めるのは、これより長いテストだけ (短いものは数が多く、測るたびに変わるのに、分け方をほとんど変えない)。
WORTH = 0.5
# GitHub の Linux の実行機が、並べて動かすテストの数。
CORES = 4


def listing(profile, *more):
    """`cargo nextest list` の答え。まだなら、ビルドもする。"""
    kind = {"watch": "dev", "fast": "shard"}[profile]
    return json.loads(subprocess.run(
        ["cargo", "nextest", "list", *PORTABLE, "--message-format", "json", "--cargo-profile", kind, *more],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    ).stdout)


def matching(answer):
    """一覧のうち、式と profile に合うテスト: (バイナリ, 名前)。"""
    return {
        (suite["binary-id"], name)
        for suite in answer["rust-suites"].values()
        for name, case in suite["testcases"].items()
        if case["filter-match"]["status"] == "matches"
    }


def divided(tests, alone, known, count):
    """`tests` を `count` 組に分ける。重いものから順に、いちばん軽い組へ。`alone` は、マシンを独り占めするテスト。"""

    def weight(test):
        return known["tests"].get(" ".join(test), known["median"]) * (CORES if test in alone else 1)

    groups, loads = [[] for _ in range(count)], [0.0] * count
    for test in sorted(tests, key=lambda test: (-weight(test), test)):
        lightest = loads.index(min(loads))
        groups[lightest].append(test)
        loads[lightest] += weight(test)
    return groups


def expressions(tests):
    """`tests` だけに合う、nextest の式。バイナリごとに 1 つ (長い 1 つにすると、Linux の引数の長さの上限に届く)。"""
    names = {}
    for binary, name in sorted(tests):
        names.setdefault(binary, []).append(f"test(={name})")
    return [f"binary_id(={binary}) & ({' | '.join(own)})" for binary, own in names.items()]


def split(shard):
    index, count = map(int, shard.split("/"))
    config = (ROOT / ".config/nextest.toml").read_text(encoding="utf-8")
    alone = re.search(r"\[\[profile\.default\.overrides\]\]\nfilter = '''\n(.*?)\n'''\nthreads-required", config, re.S)[1]
    tests = matching(listing("fast", "--profile", "fast"))
    heavy = matching(listing("fast", "--profile", "fast", "-E", alone))
    known = json.loads(SECONDS.read_text(encoding="utf-8"))
    chosen = divided(tests, heavy, known, count - 1)[index - 2]
    if not chosen:
        raise SystemExit(f"error: 組 {shard} に入るテストがありません")
    print(*expressions(chosen), sep="\n")


def listed(answer):
    """`cargo nextest list --message-format json` の答えのうち、動かすはずのテスト (#[ignore] は除く)。"""
    return sorted(
        f"{suite['binary-id']} {name}"
        for suite in answer["rust-suites"].values()
        for name, case in suite["testcases"].items()
        if not case["ignored"]
    )


def executed(junit):
    root = ElementTree.fromstring(junit)
    return sorted(
        f"{suite.get('name')} {case.get('name')}"
        for suite in root.iter("testsuite")
        for case in suite.iter("testcase")
        if case.find("skipped") is None
    )


def timed(junit):
    """動いたテストと、かかった秒。"""
    root = ElementTree.fromstring(junit)
    return {
        f"{suite.get('name')} {case.get('name')}": float(case.get("time", 0))
        for suite in root.iter("testsuite")
        for case in suite.iter("testcase")
    }


def too_slow(seconds):
    """上限を超えたテストを言う。なければ空。"""
    over = sorted(((own, name) for name, own in seconds.items() if own > LIMIT), reverse=True)
    if not over:
        return ""
    return "\n".join([
        f"error: 1 つで {LIMIT} 秒を超えるテストがあります。1 つのテストは分けて動かせないので、CI の全部がこれを待ちます。",
        *(f"  - {own:.0f} 秒: {name}" for own, name in over),
        "直し方: 調べることを減らさずに、",
        "  - 何に時間を使っているかを測り、同じ計算のくり返しをやめる",
        "  - 種類ごとに別の #[test] に分ける (ランダムなテストは、aoto_cases::usual の数の合計を減らさない)",
        "手元で測る: scripts/check.sh fast -p <クレート> <テストの名前>",
    ])


def record(shard, output, profile, doc):
    index, count = map(int, shard.split("/"))
    junit = (ROOT / f"target/nextest/{profile}/junit.xml").read_text(encoding="utf-8")
    seconds = timed(junit)
    result = {
        "shard": index, "of": count, "doc": doc,
        "ran": executed(junit), "all": listed(listing(profile)), "seconds": seconds,
    }
    path = Path(output)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(result, ensure_ascii=False), encoding="utf-8")
    print(f"組 {shard}: {len(result['ran'])} / {len(result['all'])} 個のテストを動かしました")
    if slow := too_slow(seconds):
        print(slow, file=sys.stderr)
        return 1
    return 0


def problems(records):
    """記録の束の、足りないところ。空なら、全部のテストが動いている。"""
    if not records:
        return ["記録が 1 つもありません"]
    found = []
    counts = {record["of"] for record in records}
    if len(counts) != 1:
        found.append(f"組の数が揃っていません: {sorted(counts)}")
    shards = sorted(record["shard"] for record in records)
    if shards != list(range(1, max(counts) + 1)):
        found.append(f"{max(counts)} 組のはずなのに、記録があるのは {shards} です")
    everything = set(records[0]["all"])
    if not everything:
        found.append("テストの一覧が空です")
    if any(set(record["all"]) != everything for record in records):
        found.append("組によって、テストの一覧が違います")
    ran = set().union(*(record["ran"] for record in records))
    found += [f"どの組でも動いていません: {name}" for name in sorted(everything - ran)]
    found += [f"一覧にないテストが動いています: {name}" for name in sorted(ran - everything)]
    if not any(record["doc"] for record in records):
        found.append("文書のテスト (cargo test --doc) を、どの組も動かしていません")
    return found


def check(directory):
    records = [json.loads(path.read_text(encoding="utf-8")) for path in sorted(Path(directory).rglob("*.json"))]
    found = problems(records)
    for one in sorted(records, key=lambda one: one["shard"]):
        print(f"組 {one['shard']}/{one['of']}: {len(one['ran'])} 個" + (" + 文書のテスト" if one["doc"] else "")
              + f"、テストの合計 {sum(one['seconds'].values()):.0f} 秒")
    if found:
        print("error: 分けて動かしたテストに漏れがあります。", *found, sep="\n  - ", file=sys.stderr)
        print("組を決めるのは .github/workflows/ci.yml の test の matrix (1/n から n/n まで全部)。", file=sys.stderr)
        return 1
    evidence = f"{len(records[0]['all'])} 個のテストすべてと文書のテストが、{len(records)} 組のどれかで動きました"
    print(f"ok: {evidence}")
    if os.environ.get("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(f"evidence={evidence}\n")
    return 0


def remembered(records):
    """記録の束から、書き留める秒。1 組め (いつも同じテスト) は分けないので、入れない。"""
    seconds = {name: own for record in records if not record["doc"] for name, own in record["seconds"].items()}
    kept = {name: round(own, 1) for name, own in sorted(seconds.items()) if own >= WORTH}
    return {"median": round(statistics.median(seconds.values()), 3), "tests": kept}


def renew(run):
    if run is None:
        run = subprocess.run(
            ["gh", "run", "list", "--workflow", "CI", "--branch", "main", "--status", "success", "--limit", "1",
             "--json", "databaseId", "--jq", ".[0].databaseId"],
            cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
        ).stdout.strip()
    with tempfile.TemporaryDirectory() as directory:
        subprocess.run(["gh", "run", "download", run, "--pattern", "test-shard-*", "--dir", directory], cwd=ROOT, check=True)
        records = [json.loads(path.read_text(encoding="utf-8")) for path in sorted(Path(directory).rglob("*.json"))]
    if found := problems(records):
        print(f"error: 実行 {run} では、全部のテストが動いていません。", *found[:5], sep="\n  - ", file=sys.stderr)
        return 1
    known = remembered(records)
    SECONDS.write_text(json.dumps(known, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"ok: {SECONDS.relative_to(ROOT)} を、実行 {run} の秒に書き直しました ({len(known['tests'])} 個)")
    return 0


def main(arguments):
    if arguments[:1] == ["split"] and len(arguments) == 2:
        return split(arguments[1])
    if arguments[:1] == ["renew"] and len(arguments) in (1, 2):
        return renew(arguments[1] if arguments[1:] else None)
    if arguments[:1] == ["record"] and len(arguments) in (4, 5) and arguments[4:] in ([], ["--doc"]):
        return record(*arguments[1:4], bool(arguments[4:]))
    if arguments[:1] == ["check"] and len(arguments) == 2:
        return check(arguments[1])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
