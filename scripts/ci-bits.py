#!/usr/bin/env python3
"""CI の落ちたジョブのログ (標準入力) に出た行で、書き出した音のビットの記録 (bits.txt) を書き直す。

scripts/update-golden.sh --from-ci が呼ぶ。書き直すのは、ログに行がそろっている環境だけ。手元の環境の記録と同じ名前が
すべて出ていなければ (ログが途中で切れた、別の commit の CI)、何も書かずに落ちる。
"""

import re
import sys

ROW = re.compile(r"(?:^|\s)((?:linux|macos)-(?:x86_64|aarch64)) (\S+) ([0-9a-f]{16})\s*$")
# どの commit でも、作った人の手元で記録してある環境。
HOME = "macos-aarch64"


def main() -> int:
    path = sys.argv[1]
    with open(path, encoding="utf-8") as file:
        lines = file.read().splitlines()
    recorded: dict[str, dict[str, str]] = {}
    for line in lines:
        if line and not line.startswith("#"):
            platform, name, bits = line.split(" ")
            recorded.setdefault(platform, {})[name] = bits

    found: dict[str, dict[str, str]] = {}
    for line in sys.stdin:
        if row := ROW.search(line):
            platform, name, bits = row.groups()
            if found.setdefault(platform, {}).setdefault(name, bits) != bits:
                print(f"error: ログの中で、{platform} の {name} の値が 2 通りあります。", file=sys.stderr)
                return 1

    names = list(recorded[HOME])
    for platform, rows in found.items():
        if set(rows) != set(names):
            odd = sorted(set(rows) ^ set(names))
            print(f"error: ログの {platform} の行が、{HOME} の記録とそろいません: {odd}", file=sys.stderr)
            return 1

    for platform, rows in found.items():
        before = recorded.get(platform, {})
        for name in names:
            if before.get(name) != rows[name]:
                print(f"{platform} {name}: {before.get(name, '(記録なし)')} -> {rows[name]}")
        kept = [at for at, line in enumerate(lines) if line.startswith(f"{platform} ")]
        at = kept[0] if kept else len(lines)
        lines = [line for line in lines if not line.startswith(f"{platform} ")]
        # いまの並びのまま。新しいものは後ろに。
        order = [name for name in before if name in rows] + [name for name in rows if name not in before]
        lines[at:at] = [f"{platform} {name} {rows[name]}" for name in order]
        recorded[platform] = rows
    with open(path, "w", encoding="utf-8") as file:
        file.write("\n".join(lines) + "\n")

    short = [on for on, rows in recorded.items() if set(rows) != set(names)]
    if short:
        print(
            f"error: まだ記録の足りない環境があります: {', '.join(short)}。"
            "linux は test の 4 組、Intel の Mac は desktop が終わってから、もう 1 度実行してください。",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
