// 画面を作る手順 (src/test/operationScreens.ts) の部品: 名前で探して、出るのを待って、押す。
import { fireEvent, waitFor } from "@testing-library/react";

export const nameOf = (element: Element) => element.getAttribute("aria-label") ?? element.textContent;

/**
 * `selector` に当たって `matches` を満たす要素が出るのを待つ。ボタンを 1 つ押すたびに画面を作り直し、ここを何百回も通るので、
 * すべての要素の役割・名前・見え方を計算する `findByRole` は使わない (画面のボタンが増えるほど、1 回も回数も増える)。
 */
export function shown(selector: string, what: string, matches: (element: Element) => boolean): Promise<Element> {
  const look = () => Array.from(document.querySelectorAll(selector)).find((element) => matches(element));
  // 操作のあと、もう出ていることが多い。
  const already = look();
  if (already !== undefined) return Promise.resolve(already);
  return waitFor(() => {
    const found = look();
    if (found === undefined) throw new Error(`「${what}」が出ていません`);
    return found;
  });
}
export const button = (name: string) => shown("button", name, (element) => nameOf(element) === name);
export const press = async (name: string) => {
  fireEvent.click(await button(name));
};
/** `title` を見出しに持つダイアログ。 */
export const dialog = (title = "") =>
  shown("[role=alertdialog]", title, (element) => element.textContent.includes(title));
