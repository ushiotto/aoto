// CI の撮った画像を、基準の画像にする (scripts/update-visual.sh --from-ci が呼ぶ)。
//
//   node visual/adoptPictures.ts <撮った画像> <基準の画像>
//
// 同じ画面でも、線の端の色は、撮るたびにごくわずかに揺れる。CI が同じと言う画像まで置き換えると、変えていない画面が差分に混ざり、
// 並行する PR とぶつかる。だから、CI の決まり (pictureRule.ts) で同じなら、前の基準を残す。比べるのは、CI と同じ Playwright の関数。
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { SAME_PICTURE } from "./pictureRule.ts";

/** 違えば、そのわけ。同じなら null。 */
type Comparator = (actual: Buffer, expected: Buffer, rule: typeof SAME_PICTURE) => object | null;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null;
const isMaker = (value: unknown): value is (type: string) => Comparator => typeof value === "function";

/** Playwright が画像を比べる関数。公開の API ではないので、版を上げて無くなったら、ここで分かるように落とす。 */
function pngComparator(): Comparator {
  const inside: unknown = createRequire(import.meta.url)("playwright-core/lib/coreBundle");
  const utils = isRecord(inside) ? inside["utils"] : undefined;
  const make = isRecord(utils) ? utils["getComparator"] : undefined;
  if (!isMaker(make))
    throw new Error(
      "Playwright の画像を比べる関数 (getComparator) が見つかりません。visual/adoptPictures.ts を、いまの版に合わせてください。",
    );
  return make("image/png");
}

const picturesIn = (folder: string) =>
  existsSync(folder)
    ? readdirSync(folder, { recursive: true, encoding: "utf8" })
        .filter((name) => name.endsWith(".png"))
        .toSorted()
    : [];

/** `taken` の画像を `baseline` にする。返すのは、置き換えたもの・足したもの・消したもの・わずかな揺れなので残したもの。 */
export function adoptPictures(taken: string, baseline: string) {
  const differs = pngComparator();
  const news = picturesIn(taken);
  if (news.length === 0) throw new Error(`撮った画像がありません: ${taken}`);
  const done: Record<"changed" | "added" | "removed" | "kept", string[]> = {
    changed: [],
    added: [],
    removed: [],
    kept: [],
  };
  for (const name of news) {
    const [from, to] = [join(taken, name), join(baseline, name)];
    if (existsSync(to)) {
      const [now, before] = [readFileSync(from), readFileSync(to)];
      if (now.equals(before)) continue;
      if (differs(now, before, SAME_PICTURE) === null) {
        done.kept.push(name);
        continue;
      }
      done.changed.push(name);
    } else {
      mkdirSync(dirname(to), { recursive: true });
      done.added.push(name);
    }
    copyFileSync(from, to);
  }
  for (const name of picturesIn(baseline)) {
    if (news.includes(name)) continue;
    rmSync(join(baseline, name));
    done.removed.push(name);
  }
  return done;
}

if (process.argv[1] === import.meta.filename) {
  const [, , taken = "", baseline = ""] = process.argv;
  const { changed, added, removed, kept } = adoptPictures(taken, baseline);
  process.stdout.write(
    `基準の画像: 置き換えた ${changed.length}、足した ${added.length}、消した ${removed.length}、わずかな色の揺れなので残した ${kept.length}\n`,
  );
}
