// 動いている画面から、操作できる部品と領域を読み取る。
import type { Locator, Page } from "@playwright/test";

/** 操作できる部品。一覧の行 (role=option) は、その一覧 (listbox) の中身で、1 つずつは数えない。 */
export const CONTROLS = "button:not([role=option]), select, input, [role=slider], [role=listbox]";
/** 画面の領域。 */
export const REGIONS = "header, main, section, footer";

export interface Control {
  /** 部品を描いているコンポーネント (外側から順)。 */
  component: string;
  /** アクセシビリティツリーでの役割 (button, combobox, textbox, slider)。 */
  role: string;
  /** アクセシブルな名前 (テストが getByRole で探すときの名前)。 */
  name: string;
}

/** 要素を描いている React コンポーネントの名前を、外側から順に。 */
export function componentOf(element: Locator): Promise<string> {
  return element.evaluate((node) => {
    const fiberKey = Object.keys(node).find((key) => key.startsWith("__reactFiber$"));
    const names: string[] = [];
    let fiber: unknown = fiberKey === undefined ? undefined : Reflect.get(node, fiberKey);
    while (typeof fiber === "object" && fiber !== null) {
      const type: unknown = Reflect.get(fiber, "type");
      if (typeof type === "function") names.unshift(type.name);
      fiber = Reflect.get(fiber, "return");
    }
    // ボタンを描くだけの部品 (OpButton) は、どこのボタンかを言わない。
    names.splice(0, names.length, ...names.filter((name) => name !== "OpButton"));
    // どれも App の中にあるので、App はほかに名前が無いときだけ出す。
    return names.slice(names.length > 1 ? 1 : 0).join(" › ");
  });
}

/** {@link CONTROLS} の要素が、アクセシビリティツリーで持つ役割。 */
const CONTROL_ROLES: ReadonlySet<string> = new Set([
  "button",
  "checkbox",
  "combobox",
  "listbox",
  "radio",
  "searchbox",
  "slider",
  "spinbutton",
  "textbox",
]);

type Named = Pick<Control, "role" | "name">;

/** アクセシビリティツリーの 1 行 (`- button "名前"`。記号を含む行は、全体が `'…'` で囲まれる)。役割のない行 (文字) は undefined。 */
function parseLine(line: string): Named | undefined {
  const quoted = /^\s*- '(?<text>(?:[^']|'')*)'/u.exec(line)?.groups?.["text"];
  const text = quoted === undefined ? line.replace(/^\s*- /u, "") : quoted.replaceAll("''", "'");
  const found = /^(?<role>\w+)(?: "(?<name>(?:[^"\\]|\\.)*)")?/u.exec(text);
  const role = found?.groups?.["role"];
  if (role === undefined) return undefined;
  const name: unknown = JSON.parse(`"${found?.groups?.["name"] ?? ""}"`);
  return { role, name: String(name) };
}

/** ブラウザが計算した役割と名前 (アクセシビリティツリーの 1 行め)。 */
async function roleAndName(element: Locator): Promise<Named> {
  const [line = ""] = (await element.ariaSnapshot()).split("\n");
  const found = parseLine(line);
  if (found === undefined) throw new Error(`アクセシビリティツリーの行を読めません: ${line}`);
  return found;
}

export async function describeControl(element: Locator): Promise<Control> {
  return { component: await componentOf(element), ...(await roleAndName(element)) };
}

/**
 * いま画面にある、操作できる部品すべて (画面に出ている順)。
 * 部品は 2,000 個近くになるので、1 つずつ往復せずに、ツリーを 1 回で読む。
 */
export async function listControls(page: Page): Promise<Named[]> {
  const tree = await page.locator("body").ariaSnapshot();
  const controls = tree.split("\n").flatMap((line) => {
    const found = parseLine(line);
    return found !== undefined && CONTROL_ROLES.has(found.role) ? [found] : [];
  });
  const count = await page.locator(CONTROLS).count();
  if (controls.length !== count) {
    throw new Error(
      `操作できる部品は ${count} 個あるのに、アクセシビリティツリーから読めたのは ${controls.length} 個です。ツリーに出ない部品 (aria-hidden など) か、visual/controls.ts の CONTROL_ROLES に無い役割の部品があります。`,
    );
  }
  return controls;
}
