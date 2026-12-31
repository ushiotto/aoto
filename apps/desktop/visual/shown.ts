// どの状態の画像が、ほかの画像にもあるものしか写していないか。基準の画像が上限 (src/test/pictures.test.ts) に届いたときに使う。
//
//   npm run visual:shown                  ほかの画像にもあるものしか写していない状態の一覧と、いちばん似た状態
//   npm run visual:shown -- <名前> <名前>  その状態をまとめて消すと、どの画像からも消えるもの
//
// 画面を撮る検査 (tour.spec.ts) が、撮るたびに、見えている要素 (部品、クラス、押されている・押せないなどの状態) と文字を書き出し、
// ここが窓の大きさごとに比べる。文字の中の数は同じものとみなす。位置と重なりは比べないので、消してよいかは画像も見て決める。
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";

const OUT = join(import.meta.dirname, "out");
const SUFFIX = ".shown.txt";
/** 見えているものも書き出すか。 */
export const SHOWS = process.env["AOTO_SHOWN"] !== undefined;

/** いま見えているものを、画像 `picture` の隣に書き出す。 */
export async function writeShown(page: Page, picture: string) {
  const shown = await page.evaluate(() => {
    const states = ["aria-pressed", "aria-expanded", "aria-selected", "aria-busy", "aria-disabled", "role"];
    /* oxlint-disable unicorn/consistent-function-scoping -- ページの中で動くので、外の関数は呼べない */
    /** 要素の四角のうち、窓と、はみ出しを隠す親の中に入るところがあるか。 */
    const isInSight = (element: Element) => {
      const own = element.getBoundingClientRect();
      let [left, top, right, bottom] = [own.left, own.top, own.right, own.bottom];
      const clip = (box: { left: number; top: number; right: number; bottom: number }) => {
        [left, top] = [Math.max(left, box.left), Math.max(top, box.top)];
        [right, bottom] = [Math.min(right, box.right), Math.min(bottom, box.bottom)];
      };
      clip({ left: 0, top: 0, right: innerWidth, bottom: innerHeight });
      for (let over = element.parentElement; over; over = over.parentElement)
        if (getComputedStyle(over).overflow !== "visible") clip(over.getBoundingClientRect());
      return right - left >= Math.min(own.width, 0.5) && bottom - top >= Math.min(own.height, 0.5);
    };
    /** 要素を描いている、いちばん内側のコンポーネント。 */
    const componentOf = (element: Element) => {
      const key = Object.keys(element).find((own) => own.startsWith("__reactFiber$"));
      let fiber: unknown = key === undefined ? undefined : Reflect.get(element, key);
      while (typeof fiber === "object" && fiber !== null) {
        const type: unknown = Reflect.get(fiber, "type");
        if (typeof type === "function" && type.name !== "OpButton") return type.name;
        fiber = Reflect.get(fiber, "return");
      }
      return "";
    };
    /* oxlint-enable unicorn/consistent-function-scoping */
    const lines = new Set<string>();
    for (const element of document.querySelectorAll("#root *")) {
      const drawn = element.checkVisibility({ visibilityProperty: true, opacityProperty: true });
      if (element.tagName === "OPTION" || !drawn || !isInSight(element)) continue;
      const component = componentOf(element);
      const state = states.flatMap((name_) => element.getAttribute(name_) ?? []).join(" ");
      const disabled = element.matches(":disabled") ? " disabled" : "";
      const classes = [...element.classList].toSorted().join(".");
      const operation = element instanceof HTMLElement ? (element.dataset["operation"] ?? "") : "";
      lines.add(`${component} <${element.tagName.toLowerCase()} .${classes} ${state}${disabled} ${operation}>`);
      const own = [...element.childNodes].filter((node) => node.nodeType === Node.TEXT_NODE);
      const text = own.map((node) => node.textContent ?? "").join("");
      const words = text.replaceAll(/[-−+＋]?\d[\d.,:]*/gu, "#").replaceAll(/\s+/gu, " ");
      if (words.trim() !== "") lines.add(`${component} 「${words.trim()}」`);
    }
    return [...lines].toSorted();
  });
  if (shown.length === 0)
    throw new Error("見えているものが 1 つもありません (visual/shown.ts の探し方が合っていない)。");
  writeFileSync(picture.replace(/\.png$/u, SUFFIX), shown.join("\n"));
}

/** 状態ごとの、写っているもの。窓の大きさが違えば、別のものとして数える。 */
export type Shown = ReadonlyMap<string, ReadonlySet<string>>;

/** `dropped` をまとめて消したときに、残りのどの画像にも無くなるもの。 */
export function lostWith(shown: Shown, dropped: readonly string[]): string[] {
  const unknown = dropped.filter((name) => !shown.has(name));
  if (unknown.length > 0) throw new Error(`撮っていない状態です: ${unknown.join(", ")}`);
  const every = (names: readonly string[]) => new Set(names.flatMap((name) => [...(shown.get(name) ?? [])]));
  const left = every([...shown.keys()].filter((name) => !dropped.includes(name)));
  return [...every(dropped)].filter((part) => !left.has(part));
}

/** `parts` のうち、`there` に無いものの数。 */
const countMissing = (parts: ReadonlySet<string>, there: ReadonlySet<string>) =>
  [...parts].filter((part) => !there.has(part)).length;

/** ほかの画像にもあるものしか写していない状態と、いちばん似た状態 (そこに無いものの数)。1 つずつ消すときの話で、まとめて消すなら {@link lostWith}。 */
export function withNothingOwn(shown: Shown): { name: string; nearest: string; missing: number }[] {
  return [...shown].flatMap(([name, parts]) => {
    if (lostWith(shown, [name]).length > 0) return [];
    const [nearest] = [...shown]
      .filter(([other]) => other !== name)
      .map(([other, theirs]) => {
        const missing = countMissing(parts, theirs);
        return { name, nearest: other, missing };
      })
      .toSorted((a, b) => a.missing - b.missing);
    return nearest === undefined ? [] : [nearest];
  });
}

function readShown(): Shown {
  const shown = new Map<string, Set<string>>();
  const files = existsSync(OUT) ? readdirSync(OUT, { recursive: true, encoding: "utf8" }) : [];
  for (const file of files.filter((name) => name.endsWith(SUFFIX))) {
    const [size = "", name = ""] = file.slice(0, -SUFFIX.length).split("/");
    const parts = shown.get(name) ?? new Set();
    for (const line of readFileSync(join(OUT, file), "utf8").split("\n")) parts.add(`${size}: ${line}`);
    shown.set(name, parts);
  }
  if (shown.size === 0) throw new Error("書き出したものがありません。npm run visual:shown で撮ってください。");
  return shown;
}

if (process.argv[1] === import.meta.filename) {
  const [shown, dropped] = [readShown(), process.argv.slice(2)];
  const lines =
    dropped.length > 0
      ? [`どの画像からも消えるもの (${dropped.length} つの状態を消すと):`, ...lostWith(shown, dropped)]
      : withNothingOwn(shown).map(({ name, nearest, missing }) => `${name}: ${nearest} (そこに無いもの ${missing})`);
  process.stdout.write(`${lines.join("\n")}\n`);
}
