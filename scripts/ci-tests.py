#!/usr/bin/env python3
"""分けて動かしたテストに、漏れがないかを調べる (scripts/check.sh test:<番号>/<数> と、CI の test-complete ジョブ)。

  scripts/ci-tests.py record <番号>/<数> <出力> watch|fast [--doc]  この組で動いたテストと、全部の一覧を書き留める
                                                                 (watch・fast は nextest の profile。--doc: 文書のテストもこの組で動かした)
  scripts/ci-tests.py check <ディレクトリ>                       全部の組の記録を合わせて、全部の一覧と比べる

動いたテストは nextest が書いた JUnit の結果から、全部の一覧は `cargo nextest list` (組に分けないもの) から取る。
組の分け方 (CI の matrix や nextest) を信じずに、実際に動いたものを数える。
"""
import json
import os
import subprocess
import sys
import xml.etree.ElementTree as ElementTree
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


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


def record(shard, output, profile, doc):
    index, count = map(int, shard.split("/"))
    answer = subprocess.run(
        ["cargo", "nextest", "list", "--workspace", "--exclude", "aoto-desktop", "--locked",
         "--message-format", "json", "--cargo-profile", {"watch": "dev", "fast": "shard"}[profile]],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    ).stdout
    result = {
        "shard": index, "of": count, "doc": doc,
        "ran": executed((ROOT / f"target/nextest/{profile}/junit.xml").read_text(encoding="utf-8")), "all": listed(json.loads(answer)),
    }
    path = Path(output)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(result, ensure_ascii=False), encoding="utf-8")
    print(f"組 {shard}: {len(result['ran'])} / {len(result['all'])} 個のテストを動かしました")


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
        print(f"組 {one['shard']}/{one['of']}: {len(one['ran'])} 個" + (" + 文書のテスト" if one["doc"] else ""))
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


def main(arguments):
    if arguments[:1] == ["record"] and len(arguments) in (4, 5) and arguments[4:] in ([], ["--doc"]):
        return record(*arguments[1:4], bool(arguments[4:]))
    if arguments[:1] == ["check"] and len(arguments) == 2:
        return check(arguments[1])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
