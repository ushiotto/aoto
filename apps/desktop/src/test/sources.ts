// リポジトリの決まりを検査するテストが、ソースを読むための道具。
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

/** apps/desktop/src */
export const SRC = join(import.meta.dirname, "..");

export interface Source {
  /** src からの相対パス (例: "logic/cli.ts") */
  path: string;
  text: string;
}

/** src 以下のすべてのファイルのパス (src からの相対)。 */
export function listSources(): string[] {
  return readdirSync(SRC, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(SRC, join(entry.parentPath, entry.name)));
}

export const isTest = (path: string) => path.startsWith("test/") || /\.test\.tsx?$/u.test(path);
export const isCode = (path: string) => /\.tsx?$/u.test(path) && !path.endsWith(".d.ts");

/** 画面を作っている手書きのコード (生成された型とテストを除く)。 */
export function guiSources(): Source[] {
  return listSources()
    .filter((path) => isCode(path) && !isTest(path) && !path.startsWith("bindings/"))
    .map((path) => ({ path, text: readFileSync(join(SRC, path), "utf8") }));
}

/** 生成された `Command` の variant 名。 */
export function commandVariants(): string[] {
  const generated = readFileSync(join(SRC, "bindings/Command.ts"), "utf8");
  return Array.from(generated.matchAll(/"type": "(\w+)"/gu), (match) => match[1] ?? "");
}

/** 生成された `Request` の op 名 (アプリに頼めることのすべて)。 */
export function requestOps(): string[] {
  const generated = readFileSync(join(SRC, "bindings/Request.ts"), "utf8");
  return Array.from(generated.matchAll(/"op": "(\w+)"/gu), (match) => match[1] ?? "");
}

/** src/logic/ の、Command を組み立てている宣言。 */
export interface CommandBuilder {
  path: string;
  /** 宣言の名前 (例: "stepGain") */
  name: string;
  exported: boolean;
  variants: string[];
}

const DECLARATION = /^(export )?(?:async )?(?:function|const) (\w+)/u;

/** ファイルをトップレベルの宣言ごとに区切り、`tag: "<variant>"` を組み立てているものを返す。 */
function buildersIn({ path, text }: Source, variants: string[], tag: "type" | "op"): CommandBuilder[] {
  const built = new RegExp(`\\b${tag}: "(\\w+)"`, "gu");
  const builders: CommandBuilder[] = [];
  let current: CommandBuilder | null = null;
  for (const line of text.split("\n")) {
    const declaration = DECLARATION.exec(line);
    if (declaration) {
      current = { path, name: declaration[2] ?? "", exported: declaration[1] !== undefined, variants: [] };
      builders.push(current);
    }
    for (const match of line.matchAll(built)) {
      const variant = match[1] ?? "";
      if (current && variants.includes(variant)) current.variants.push(variant);
    }
  }
  return builders.filter((builder) => builder.variants.length > 0);
}

/** 手書きのコードの中で Command を組み立てている宣言すべて。 */
export function commandBuilders(sources: Source[], variants: string[]): CommandBuilder[] {
  return sources.flatMap((source) => buildersIn(source, variants, "type"));
}

/** 手書きのコードの中で Request (`{ op: "<名前>", ... }`) を組み立てている宣言すべて。 */
export function requestBuilders(sources: Source[], ops: string[]): CommandBuilder[] {
  return sources.flatMap((source) => buildersIn(source, ops, "op"));
}

/** その宣言が、ほかのファイルから名前で使われているか。export していない宣言は同じファイルの中で使われる。 */
export function isCalled(builder: CommandBuilder, sources: Source[]): boolean {
  if (!builder.exported) return true;
  const name = new RegExp(`\\b${builder.name}\\b`, "u");
  return sources.some((other) => other.path !== builder.path && name.test(other.text));
}
