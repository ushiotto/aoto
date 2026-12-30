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

/** 描いた画素。`data` は、左上から RGBA の順。 */
interface Pixels {
  width: number;
  height: number;
  data: Uint8Array;
}
const isPixels = (value: unknown): value is Pixels =>
  isRecord(value) &&
  typeof value["width"] === "number" &&
  typeof value["height"] === "number" &&
  ArrayBuffer.isView(value["data"]);

/** Playwright が中に持つ、PNG を読む関数。これも公開の API ではない。 */
function pngReader(): (png: Buffer) => Pixels {
  const inside: unknown = createRequire(import.meta.url)("playwright-core/lib/utilsBundle");
  const png = isRecord(inside) ? inside["PNG"] : undefined;
  const sync = typeof png === "function" && "sync" in png ? png.sync : undefined;
  const read = isRecord(sync) ? sync["read"] : undefined;
  return (bytes) => {
    const pixels: unknown = typeof read === "function" ? Reflect.apply(read, sync, [bytes]) : null;
    if (isPixels(pixels)) return pixels;
    throw new Error(
      "Playwright の PNG を読む関数が見つかりません。visual/adoptPictures.ts を、いまの版に合わせてください。",
    );
  };
}

/** 変わった画素をすべて囲む四角 (`左,上 幅x高さ`)。多くの画像の同じところが変わったのか、思わぬところまで変わったのかを見分ける。 */
function changedArea(now: Pixels, before: Pixels): string {
  const { width, height } = now;
  if (width !== before.width || height !== before.height)
    return `大きさが ${before.width}x${before.height} から ${width}x${height}`;
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let at = 0; at < now.data.length; at += 1) {
    if (now.data[at] === before.data[at]) continue;
    const pixel = Math.floor(at / 4);
    const [x, y] = [pixel % width, Math.floor(pixel / width)];
    [left, top, right, bottom] = [Math.min(left, x), Math.min(top, y), Math.max(right, x), Math.max(bottom, y)];
  }
  return `${left},${top} ${right - left + 1}x${bottom - top + 1}`;
}

const picturesIn = (folder: string) =>
  existsSync(folder)
    ? readdirSync(folder, { recursive: true, encoding: "utf8" })
        .filter((name) => name.endsWith(".png"))
        .toSorted()
    : [];

/** `taken` の画像を `baseline` にする。返すのは、置き換えたもの (と、それぞれの変わったところ `areas`)・足したもの・消したもの・わずかな揺れなので残したもの。 */
export function adoptPictures(taken: string, baseline: string) {
  const [differs, read] = [pngComparator(), pngReader()];
  const news = picturesIn(taken);
  if (news.length === 0) throw new Error(`撮った画像がありません: ${taken}`);
  const done: Record<"changed" | "areas" | "added" | "removed" | "kept", string[]> = {
    changed: [],
    areas: [],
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
      done.areas.push(changedArea(read(now), read(before)));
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
  const { changed, areas, added, removed, kept } = adoptPictures(taken, baseline);
  for (const [at, name] of changed.entries()) process.stdout.write(`${name}: ${areas[at] ?? ""}\n`);
  process.stdout.write(
    `基準の画像: 置き換えた ${changed.length}、足した ${added.length}、消した ${removed.length}、わずかな色の揺れなので残した ${kept.length}\n`,
  );
}
