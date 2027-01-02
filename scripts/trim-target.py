#!/usr/bin/env python3
"""この作業場所の target/ から、もう使わないビルドを消す。

    scripts/trim-target.py            何がどれだけ空くかを言うだけで、何も消さない
    scripts/trim-target.py --remove   言ってから、消す

cargo は、コードが変わるたびに、自分たちのクレートのビルドを足し、前のものを消さない。消すのは、最後に取り込んだ `main` の commit より
前に作ったものだけ:

- `target/<プロファイル>/build/<自分たちのクレート>/` の中のフォルダ
- `target/<プロファイル>/incremental/` の中のフォルダ

どちらも、要れば cargo が作り直す。外の依存のビルド、できあがった `aoto`、`target/notes` などには触らない。リンクはたどらない。
見るのは、このスクリプトのある作業場所の target/ だけ (`CARGO_TARGET_DIR` は見ない)。
"""

import fcntl
import os
import shutil
import subprocess
import sys
from contextlib import ExitStack
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROFILES = ("debug", "fast", "shard", "release")


def merged():
    """最後に取り込んだ main の commit の時刻。いまの作業場所が、まだ取り込んでいない main は数えない。"""
    git = ["git", "-C", str(ROOT)]
    base = subprocess.run([*git, "merge-base", "HEAD", "origin/main"], capture_output=True, text=True, check=True)
    return int(subprocess.run([*git, "log", "-1", "--format=%ct", base.stdout.strip()], capture_output=True, text=True, check=True).stdout)


def folders(path):
    """中のフォルダ。path までのどこかがリンクなら、空。"""
    steps = [path, *path.parents][: len(path.relative_to(ROOT).parts)]
    if not path.is_dir() or any(own.is_symlink() for own in steps):
        return []
    return sorted(Path(own.path) for own in os.scandir(path) if own.is_dir(follow_symlinks=False))


def seen(folder):
    """いちばん新しいファイルの時刻と、大きさ。"""
    newest, size = 0, 0
    for inside, _, files in os.walk(folder):
        for name in files:
            own = os.lstat(Path(inside, name))
            newest, size = max(newest, own.st_mtime), size + own.st_blocks * 512
    return newest, size


def old(since):
    """消してよいフォルダと、その大きさ。"""
    # アプリ本体のクレートだけ、crates/ の外にある。
    ours = [own.name for own in folders(ROOT / "crates")] + ["aoto-desktop"]
    for profile in PROFILES:
        home = ROOT / "target" / profile
        units = [unit for name in ours for unit in folders(home / "build" / name)]
        for folder in [*units, *folders(home / "incremental")]:
            newest, size = seen(folder)
            if newest < since:
                yield folder, size


def places(pids):
    """プロセスのいるフォルダ。"""
    if not pids:
        return []
    if Path("/proc/self/cwd").exists():
        links = [Path("/proc", pid, "cwd") for pid in pids]
        return [os.readlink(link) for link in links if os.access(link, os.R_OK)]
    told = subprocess.run(["lsof", "-a", "-d", "cwd", "-Fn", "-p", ",".join(pids)], capture_output=True, text=True, check=False).stdout
    return [line[1:] for line in told.splitlines() if line.startswith("n")]


def in_use():
    """この target/ のものか、この作業場所の cargo (nextest も) が動いているか。錠は、テストを動かしているあいだは取られていない。"""
    listed = subprocess.run(["ps", "-axo", "pid=,command="], capture_output=True, text=True, check=True).stdout
    running = [line.split(None, 1) for line in listed.splitlines() if len(line.split(None, 1)) == 2]
    if any(f"{ROOT}/target/" in command for _, command in running):
        return True
    cargo = [pid for pid, command in running if Path(command.split()[0]).name.startswith("cargo")]
    return any(Path(place) == ROOT or ROOT in Path(place).parents for place in places(cargo))


def hold(stack):
    """cargo の錠を持つ。消しているあいだに、ビルドが始まらない。取れなければ、いまビルドしている。"""
    for profile in PROFILES:
        for lock in sorted((ROOT / "target" / profile).glob(".cargo*lock")):
            if lock.is_symlink():
                continue
            file = stack.enter_context(lock.open("rb"))
            try:
                fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return False
    return True


def tell(target, found):
    for profile in PROFILES:
        own = [size for folder, size in found if folder.relative_to(target).parts[0] == profile]
        if own:
            print(f"target/{profile}: {len(own)} 個、{sum(own) / 1e9:.1f} GB")
    print(f"合わせて {len(found)} 個、{sum(size for _, size in found) / 1e9:.1f} GB (最後に取り込んだ main より前のビルド)", flush=True)


def remove(folder):
    """消せたか。途中で止まっても、cargo が作り直すように、ビルドの指紋から消す。"""
    try:
        for own in folders(folder):
            if own.name == "fingerprint":
                shutil.rmtree(own)
        shutil.rmtree(folder)
    except OSError as error:
        return f"{folder.relative_to(ROOT)}: {error.strerror}"
    return None


def main(told):
    if told not in ([], ["--remove"]):
        sys.exit(__doc__)
    target = ROOT / "target"
    if target.is_symlink():
        sys.exit("error: target/ がリンクなので、触りません。")
    if not told:
        tell(target, list(old(merged())))
        print("まだ何も消していません。消すときは: scripts/trim-target.py --remove")
        return
    with ExitStack() as stack:
        if not hold(stack) or in_use():
            sys.exit("error: この作業場所でビルドかテストが動いているので、消しません。終わってから、もう 1 度。")
        found = list(old(merged()))
        tell(target, found)
        left = [why for why in (remove(folder) for folder, _ in found) if why]
    if left:
        sys.exit("\n".join([f"error: {len(left)} 個は消せませんでした。ほかは消しました。", *left]))
    print("消しました。")


if __name__ == "__main__":
    main(sys.argv[1:])
