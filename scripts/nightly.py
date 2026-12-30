#!/usr/bin/env python3
"""ランダムなテストだけを、普段の何十倍もの数で回す (.github/workflows/nightly.yml が、毎晩 main で)。

  scripts/nightly.py plan <出力> [--shards N] [--package P]... 全部のテストを普段の数で 1 度動かし、ランダムなものと、かかる時間を
                                                             見つけて、N 組に分ける (時間がそろうように)
  scripts/nightly.py run <計画> <番号> <出力>                  その組を回す (1 つのテストにかける時間は、plan の --minutes)
  scripts/nightly.py report <ディレクトリ> [--issue]           計画と結果を全部合わせて言う。--issue: 見つけたものを issue に書く。
                                                             見つけたものがあれば、書いたあとで失敗して終わる

ランダムなテストの一覧は、どこにも書かない: 数を決める aoto_cases::usual が、呼ばれたことを AOTO_CASES_LOG のファイルに残す。
時計はテストの中に入れない: 数を 1、4、16…倍と増やしながら、毎回別のプロセスで、時間の分だけ回す。時間で切った回は数えない。
"""
import argparse
import concurrent.futures
import contextlib
import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TITLE = "Nightly random tests"
AUTHOR = "github-actions[bot]"
# 1 度に何倍ずつ増やすか。
STEP = 4
# 見込みより遅い回のために、残りの時間のうち使うつもりの割合。
SURE = 0.8
# 例を縮める時間の上限 (秒)。proptest は、縮め終えるまで seed を言わない。
SHRINK = 60
# 回を殺すまでの、時間の分を超えたあとの待ち (縮め終えて、seed を言うまで)。
GRACE = SHRINK + 30
# 1 つのテストで探す、違う見つけものの数と、同じものに続けて当たったらやめる数。
KINDS, SAME = 5, 6
LONGEST = 4_000


def watched(config):
    """最適化せずに動かすテスト (.config/nextest.toml の profile.watch) を選ぶ関数。"""
    text = config.split("[profile.watch]")[1].split("[profile.")[0]
    binaries = set(re.findall(r"binary_id\(([^)]+)\)", text))
    names = [re.compile(own.replace("\\/", "/")) for own in re.findall(r"test\(/(.+?)/\)", text)]
    if not binaries or not names:
        raise SystemExit("error: .config/nextest.toml の profile.watch を読めません (scripts/nightly.py の watched)")
    return lambda binary, name: binary in binaries or any(own.search(name) for own in names)


def built(profile, packages):
    """`profile` で作ったテストのバイナリ: (名前, 実行ファイル, 動かす場所)。"""
    chosen = [f"-p={own}" for own in packages] or ["--workspace", "--exclude=aoto-desktop"]
    answer = subprocess.run(
        # --lib などで絞らない: ライブラリのないクレート (aoto-desktop) では、cargo が断る。
        ["cargo", "test", "--locked", "--no-run", "--profile", profile,
         "--message-format=json-render-diagnostics", *chosen],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    ).stdout
    found = []
    for line in answer.splitlines():
        own = json.loads(line)
        if own.get("reason") != "compiler-artifact" or not own.get("executable") or not own["profile"]["test"]:
            continue
        place = Path(own["manifest_path"]).parent
        package = re.search(r'^name = "(.+?)"', (place / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]
        kind, name = own["target"]["kind"][0], own["target"]["name"]
        binary = {"test": f"{package}::{name}", "bin": f"{package}::bin/{name}"}.get(kind, package)
        found.append((binary, own["executable"], str(place)))
    return found


def tests(packages):
    """動かすテスト: {"binary", "name", "profile", "exe", "cwd"}。"""
    watch = watched((ROOT / ".config/nextest.toml").read_text(encoding="utf-8"))
    found = []
    for profile, wanted in (("fast", False), ("test", True)):
        for binary, exe, cwd in built(profile, packages):
            listed = subprocess.run([exe, "--list", "--format=terse"], cwd=cwd, stdout=subprocess.PIPE, text=True, check=True)
            ignored = subprocess.run([exe, "--list", "--format=terse", "--ignored"], cwd=cwd, stdout=subprocess.PIPE, text=True, check=True)
            skip = set(ignored.stdout.splitlines())
            for line in listed.stdout.splitlines():
                name = line.removesuffix(": test")
                if line.endswith(": test") and line not in skip and watch(binary, name) is wanted:
                    found.append({"binary": binary, "name": name, "profile": profile, "exe": exe, "cwd": cwd})
    return found


def title(test):
    return f"{test['binary']} {test['name']}"


def once(test, times, limit, log=None):
    """1 回。(終わり方, かかった秒, 出力)。終わり方は "ok"・"failed"・"cut" (時間で切った)。"""
    env = dict(os.environ, AOTO_CASES_TIMES=str(times), PROPTEST_MAX_SHRINK_TIME=str(SHRINK * 1000), RUST_BACKTRACE="0")
    if log:
        env["AOTO_CASES_LOG"] = str(log)
    start = time.monotonic()
    with tempfile.TemporaryFile() as output:
        # テストが起こしたプロセスごと止められるように、組にする。
        child = subprocess.Popen(
            [test["exe"], "--exact", test["name"], "--nocapture"], cwd=test["cwd"], env=env,
            stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT, start_new_session=True,
        )
        try:
            end = "failed" if child.wait(limit) else "ok"
        except subprocess.TimeoutExpired:
            # 止める前に、自分で終わっていることがある。
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(child.pid, signal.SIGKILL)
            child.wait()
            end = "cut"
        spent = time.monotonic() - start
        output.seek(0)
        return end, spent, output.read().decode("utf-8", "replace")


def clean(text):
    """公開の issue に出せる形: マシンのパスを消し、長さを切る。"""
    text = text.replace(str(ROOT) + "/", "").replace(str(ROOT), ".")
    text = re.sub(r"(?<![\w.])/(?:Users|home|root|private|tmp|var|opt|github)\b[^\s\"'`),;:]*", "<path>", text)
    text = "".join(own for own in text if own == "\n" or own == "\t" or own.isprintable())
    return text if len(text) <= LONGEST else text[:LONGEST] + "\n… (長いので切った)"


def failure(output):
    """落ちた出力から: seed の行と、縮めた例と、何が違ったか。"""
    seeds = re.findall(r"^cc [0-9a-f]{64}", output, re.M)
    shrunk = re.search(r"^minimal failing input: (.*?)(?=^\tsuccesses: |\Z)", output, re.M | re.S)
    why = re.findall(r"^(?:Test failed|Test aborted|[^\n]*Test failed): ([^\n]*)", output, re.M)
    panicked = re.findall(r"panicked at [^\n]*\n([^\n]*)", output)
    return {
        "seeds": sorted(set(seeds)),
        "input": clean(shrunk[1].strip()) if shrunk else None,
        "why": clean((why or panicked or [output.strip()[-600:]])[-1]),
    }


def kept(root=ROOT):
    """proptest が seed を書き足すファイル。"""
    found = []
    for folder, inside, files in os.walk(root):
        # 中を見ると、それだけで何十秒もかかる。
        inside[:] = [own for own in inside if own not in ("target", "node_modules", ".git")]
        found += [Path(folder) / own for own in files if "proptest-regressions" in str(Path(folder).relative_to(root) / own)]
    return found


FILES = threading.Lock()


def forget(seeds, root=ROOT):
    """見つけた seed を、ファイルから消す。残すと、次の回がはじめにそれを試して、同じところで落ち、先を見ない。"""
    with FILES:
        for path in kept(root):
            text = path.read_text(encoding="utf-8")
            left = "".join(line for line in text.splitlines(True) if not line.startswith(tuple(seeds)))
            if left != text:
                path.write_text(left, encoding="utf-8")


def search(test, budget, once=once, forget=forget, clock=time.monotonic):
    """1 つのテストを `budget` 秒まで回す。`seen`: 終わりまで回せた数 (普段の数の何倍か)。"""
    start, times, pace = clock(), 1, max(test["seconds"], 0.01)
    result = {"test": title(test), "seen": 0, "rounds": 0, "cut": 0, "found": []}
    same = 0
    while True:
        left = budget - (clock() - start)
        # 残りの時間に収まる数まで。
        times = min(times, int(left * SURE / pace))
        if times < 1:
            break
        end, spent, output = once(test, times, left + GRACE)
        if end == "ok":
            result["seen"] += times
            result["rounds"] += 1
            pace = max(spent / times, 0.001)
            times *= STEP
            continue
        if end == "cut":
            result["cut"] += 1
            if "panicked at" in output:
                add(result["found"], failure(output) | {"unfinished": True})
            break
        own = failure(output)
        forget(own["seeds"])
        same = 0 if add(result["found"], own) else same + 1
        if len(result["found"]) >= KINDS or same >= SAME or not own["seeds"]:
            break
    return result


def key(own):
    """同じ見つけものかを比べる値。issue に入れるために例を短く切っても変わらないように、切る前のものを持っておく。"""
    return own.get("key") or hashlib.sha256((own["input"] or "why: " + own["why"]).encode()).hexdigest()


def add(found, own):
    """違う見つけものなら足す。縮めた例が同じなら、同じもの: seed だけを足す。"""
    for known in found:
        if key(known) == key(own):
            known["seeds"] = sorted({*known["seeds"], *own["seeds"]})[:SAME]
            return False
    found.append(own)
    return True


def share(tests, shards, budget):
    """時間がそろうように分ける。1 つのテストが使うのは、`budget` 秒か、普段の 1 回が長ければその分。"""
    loads = [[0.0, index, []] for index in range(shards)]
    for test in sorted(tests, key=lambda own: (-own["seconds"], title(own))):
        least = min(loads)
        least[0] += max(budget, test["seconds"])
        least[2].append(test)
    return [sorted(own[2], key=title) for own in sorted(loads, key=lambda own: own[1])]


def plan(arguments):
    everything = tests(arguments.package)
    found, broken = [], []

    def look(test):
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "cases"
            end, spent, output = once(test, 1, 1_200, log)
            if not log.exists():
                return
            found.append({key: test[key] for key in ("binary", "name", "profile")} | {"seconds": round(spent, 3)})
            if end != "ok":
                own = failure(output)
                forget(own["seeds"])
                broken.append(title(test))

    with concurrent.futures.ThreadPoolExecutor(arguments.jobs) as pool:
        list(pool.map(look, everything))
    if not found:
        raise SystemExit("error: ランダムなテストが 1 つも見つかりません (aoto_cases::usual が AOTO_CASES_LOG に書いていない)")
    shards = share(found, arguments.shards, arguments.minutes * 60)
    Path(arguments.output).write_text(json.dumps({"packages": arguments.package, "minutes": arguments.minutes, "shards": shards}, ensure_ascii=False), encoding="utf-8")
    print(f"{len(everything)} 個のうち、ランダムなテストは {len(found)} 個。{arguments.shards} 組に分けました")
    for own in broken:
        print(f"普段の数で、もう落ちています: {own}")


def run(arguments):
    chosen = json.loads(Path(arguments.plan).read_text(encoding="utf-8"))
    here = {(own["binary"], own["name"]): own for own in tests(chosen["packages"])}
    mine = [here[own["binary"], own["name"]] | own for own in chosen["shards"][arguments.shard - 1]]
    results = []

    def look(test):
        own = search(test, chosen["minutes"] * 60)
        results.append(own)
        print(f"{own['test']}: {said(own)}", flush=True)

    with concurrent.futures.ThreadPoolExecutor(arguments.jobs) as pool:
        list(pool.map(look, mine))
    Path(arguments.output).write_text(json.dumps(results, ensure_ascii=False), encoding="utf-8")


def said(own):
    """見たところまでを言う。見ていないものを、通ったとは言わない。"""
    parts = [f"普段の {own['seen']} 倍の数を見た" if own["seen"] else "終わりまで見た回がない"]
    if own["cut"]:
        parts.append("時間で切った回がある (数えていない)")
    if own["found"]:
        parts.append(f"落ちる例が {len(own['found'])} 種類")
    return "、".join(parts)


def fenced(text):
    """中の文字が、囲いを閉じられないように囲む。"""
    longest = max((len(own) for own in re.findall(r"`+", text)), default=0)
    fence = "`" * max(3, longest + 1)
    return f"{fence}text\n{text}\n{fence}"


STATE = re.compile(r"<!-- nightly-state (.*?) -->", re.S)


def known(body):
    match = STATE.search(body or "")
    return json.loads(match[1]) if match else {}


def merged(before, results):
    """前からの見つけものに、今夜のものを足す。(全部, 新しいテストか、新しい種類が増えたもの)。"""
    state, news = json.loads(json.dumps(before)), []
    for own in results:
        for found in own["found"]:
            if add(state.setdefault(own["test"], []), dict(found)) and own["test"] not in news:
                news.append(own["test"])
    return state, news


def body(state, note):
    lines = [
        "毎晩 `main` で、ランダムなテストだけを普段の何十倍もの数で回して (`.github/workflows/nightly.yml`)、見つけたもの。",
        "",
        "直すときは、`cc …` の行をそのテストの `proptest-regressions` に足し、直しと一緒に、それだけの PR にする"
        " (docs/development.md の「ランダムなテストの数」)。全部直ったら閉じる。次に見つけたら、新しい issue になる。",
        "",
        note,
    ]
    for test, found in sorted(state.items()):
        lines += ["", "### `" + re.sub(r"[^\w:/ .-]", "?", test) + "`"]
        for own in found:
            if own.get("unfinished"):
                lines += ["", "時間のうちに縮め終わらなかった。seed はない。"]
            lines += ["", fenced("\n".join([*own["seeds"], own["why"]]))]
            if own["input"]:
                lines += ["", fenced(own["input"])]
    # HTML のコメントを、中の文字が閉じられないようにする。
    packed = json.dumps(state, ensure_ascii=True).replace("<", "\\u003c").replace(">", "\\u003e").replace("--", "-\\u002d")
    return "\n".join(lines) + f"\n\n<!-- nightly-state {packed} -->\n"


def gh(*arguments, **more):
    return subprocess.run(["gh", *arguments], stdout=subprocess.PIPE, text=True, check=True, **more).stdout


def write_issue(results, note, gh=gh):
    listed = json.loads(gh("issue", "list", "--state", "open", "--limit", "1000", "--json", "number,title,author,body"))
    mine = [own for own in listed if own["title"] == TITLE and own["author"]["login"] in (AUTHOR, "app/github-actions")]
    before = known(mine[0]["body"]) if mine else {}
    state, news = merged(before, results)
    if not any(own["found"] for own in results):
        return "見つけたものはないので、issue には書きません"
    text = body(state, note)
    # GitHub の上限は 65,536 文字。入らなければ、縮めた例を短くする。
    size = LONGEST
    while len(text) > 60_000 and size > 100:
        size //= 2
        for found in state.values():
            for own in found:
                own["key"] = key(own)
                own["input"] = own["input"] and own["input"][:size]
                own["why"] = own["why"][:size]
        text = body(state, note)
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "body.md"
        path.write_text(text, encoding="utf-8")
        if not mine:
            return gh("issue", "create", "--title", TITLE, "--body-file", str(path)).strip()
        number = str(mine[0]["number"])
        gh("issue", "edit", number, "--body-file", str(path))
        if news:
            path.write_text("新しい見つけもの:\n\n" + "\n".join("- `" + re.sub(r"[^\w:/ .-]", "?", own) + "`" for own in news) + "\n", encoding="utf-8")
            gh("issue", "comment", number, "--body-file", str(path))
        return f"#{number} に書きました"


def missing(plans, results):
    """計画にあって、どの組の結果にもないテスト。"""
    done = {own["test"] for own in results}
    return sorted({title(own) for chosen in plans for shard in chosen["shards"] for own in shard} - done)


def report(arguments):
    plans = [json.loads(path.read_text(encoding="utf-8")) for path in sorted(Path(arguments.folder).rglob("plan*.json"))]
    results = [own for path in sorted(Path(arguments.folder).rglob("result-*.json")) for own in json.loads(path.read_text(encoding="utf-8"))]
    results.sort(key=lambda own: (own["seen"], own["test"]))
    lines = [f"- `{own['test']}`: {said(own)}" for own in results]
    lacking = missing(plans, results)
    lines += [f"- `{own}`: **動いていない**" for own in lacking]
    print("\n".join(lines))
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write("\n".join(lines) + "\n")
    if arguments.issue:
        print(write_issue(results, os.environ.get("NIGHTLY_NOTE", "")))
    if not plans or lacking:
        print(f"error: 計画が {len(plans)} 個。{len(lacking)} 個のテストの結果がありません", file=sys.stderr)
    # 緑なら、何も見つからなかったと読まれる。
    fallen = [own["test"] for own in results if own["found"]]
    if fallen:
        print(f"error: 落ちる例が見つかったテストが {len(fallen)} 個: {'、'.join(fallen)}", file=sys.stderr)
    return 1 if not plans or lacking or fallen else 0


def main(arguments):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    actions = parser.add_subparsers(required=True)
    own = actions.add_parser("plan")
    own.add_argument("output")
    own.add_argument("--shards", type=int, default=1)
    own.add_argument("--minutes", type=float, default=5)
    own.add_argument("--package", action="append", default=[])
    own.set_defaults(act=plan)
    own = actions.add_parser("run")
    own.add_argument("plan")
    own.add_argument("shard", type=int)
    own.add_argument("output")
    own.set_defaults(act=run)
    own = actions.add_parser("report")
    own.add_argument("folder")
    own.add_argument("--issue", action="store_true")
    own.set_defaults(act=report)
    for own in actions.choices.values():
        own.add_argument("--jobs", type=int, default=os.cpu_count(), help="並べて動かす数 (既定は CPU の数)")
    chosen = parser.parse_args(arguments)
    return chosen.act(chosen)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
