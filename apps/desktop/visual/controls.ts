// 動いている画面から、操作できる部品と領域を読み取る。
import type { Locator, Page } from "@playwright/test";

/** 操作できる部品。 */
export const CONTROLS = "button, select, input, [role=slider]";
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

/** ブラウザが計算した役割と名前 (アクセシビリティツリーの 1 行め: `- button "名前"`)。 */
async function roleAndName(element: Locator): Promise<Pick<Control, "role" | "name">> {
  const [line = ""] = (await element.ariaSnapshot()).split("\n");
  const found = /^- (?<role>\w+)(?: "(?<name>(?:[^"\\]|\\.)*)")?/u.exec(line);
  const role = found?.groups?.["role"];
  if (role === undefined) throw new Error(`アクセシビリティツリーの行を読めません: ${line}`);
  const name: unknown = JSON.parse(`"${found?.groups?.["name"] ?? ""}"`);
  return { role, name: String(name) };
}

export async function describeControl(element: Locator): Promise<Control> {
  return { component: await componentOf(element), ...(await roleAndName(element)) };
}

/** いま画面にある、操作できる部品すべて (画面に出ている順)。 */
export async function listControls(page: Page): Promise<Pick<Control, "role" | "name">[]> {
  const elements = await page.locator(CONTROLS).all();
  return Promise.all(elements.map((element) => roleAndName(element)));
}
