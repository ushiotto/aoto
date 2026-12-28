// 機能地図 (docs/feature-map.md) の読み書き。表の中身は featureMap.spec.ts が動いている画面から作る。
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { cliOnly } from "../src/cliOnly";
import { commandVariants } from "../src/test/sources";
import type { Control } from "./controls";

export const FEATURE_MAP = join(import.meta.dirname, "../../../docs/feature-map.md");

export interface Region {
  /** 要素とクラス (例: `header.bar`)。 */
  element: string;
  component: string;
}

/** 表の 1 行: この部品を、こう操作すると、これが送られる。 */
export interface Row extends Control {
  /** 操作のしかた (クリック、選択、ドラッグ、キー)。 */
  gesture: string;
  /** 送られるもの。Command の type か、ファイル操作 (new / open / save)。画面の中だけで終わるなら空。 */
  sends: string[];
}

const code = (text: string) => `\`${text}\``;
const line = (cells: string[]) => `| ${cells.join(" | ")} |`;
const table = (head: string[], rows: string[][]) =>
  [line(head), line(head.map(() => "---")), ...rows.map((cells) => line(cells))].join("\n");

export function formatFeatureMap(regions: Region[], rows: Row[]): string {
  return [
    "# 機能地図",
    "",
    "<!-- 生成物。手で書き換えない。scripts/update-visual.sh が、動いている画面 (apps/desktop/visual/featureMap.spec.ts) から作り直す。 -->",
    "",
    "## 領域",
    "",
    table(
      ["領域", "コンポーネント"],
      regions.map((region) => [code(region.element), region.component]),
    ),
    "",
    "## 操作",
    "",
    table(
      ["コンポーネント", "役割", "アクセシブルな名前", "操作", "送るもの (`Command` の type / ファイル操作)"],
      rows.map((row) => [
        row.component,
        row.role,
        code(row.name),
        row.gesture,
        row.sends.length > 0 ? row.sends.map((sent) => code(sent)).join(" ") : "— (画面の中だけ)",
      ]),
    ),
    "",
  ].join("\n");
}

/** 画面から送れるはずの Command のうち、`rows` のどの操作からも送られなかったもの。 */
export function neverSent(rows: readonly Row[]): string[] {
  const sent = new Set(rows.flatMap((row) => row.sends));
  return commandVariants().filter((variant) => !Object.hasOwn(cliOnly, variant) && !sent.has(variant));
}

/** コミット済みの機能地図にある部品 (役割と名前)。 */
export function mappedControls(): Pick<Control, "role" | "name">[] {
  const operations = readFileSync(FEATURE_MAP, "utf8").split("## 操作")[1] ?? "";
  return operations
    .split("\n")
    .map((row) => row.split(" | "))
    .flatMap(([, role, name]) => {
      const literal = /^`(?<name>.*)`$/u.exec(name ?? "")?.groups?.["name"];
      return role === undefined || literal === undefined ? [] : [{ role, name: literal }];
    });
}

/** 表の名前を、実際の名前に当てはまるかを見る型にする。`<track>` や `<chain>` などは任意の文字、数字は任意の数。 */
function pattern(name: string): RegExp {
  const source = name
    .split(/(<[a-z]+>|\d+(?:\.\d+)?)/u)
    .map((part, index) => {
      if (index % 2 === 0) return part.replaceAll(/[.*+?^${}()|[\]\\]/gu, String.raw`\$&`);
      return part.startsWith("<") ? ".+" : String.raw`\d+(?:\.\d+)?`;
    })
    .join("");
  return new RegExp(`^${source}$`, "u");
}

/** 機能地図に載っていない部品。 */
export function unmapped<T extends Pick<Control, "role" | "name">>(controls: T[], mapped = mappedControls()): T[] {
  const known = mapped.map((row) => ({ role: row.role, name: pattern(row.name) }));
  return controls.filter((control) => !known.some((row) => row.role === control.role && row.name.test(control.name)));
}
