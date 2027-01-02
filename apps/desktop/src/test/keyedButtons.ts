// 人がキーを付けると画面のボタンを押す操作 (src/logic/keyPlaces.ts の press) を、キーとポインターの両方で押す (src/test/operationKeys.test.tsx)。
import { act, cleanup, fireEvent } from "@testing-library/react";
import { AREA_ATTRIBUTE, OWNER_ATTRIBUTE } from "../logic/keyFocus";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { renderApp, requests, serve } from "./appHarness";
import { app } from "./appRole";
import { tick } from "./closeHarness";
import { keyReport } from "./keyModel";
import { SCREENS, STATE } from "./operationScreens";
import { nameOf } from "./screenSteps";

export const PRESSED = OPERATIONS.filter(({ press }) => press !== undefined);
const buttonsOf = (root: ParentNode, id: string) =>
  Array.from(root.querySelectorAll<HTMLButtonElement>(`button[data-operation="${id}"]`));

/** ボタンのある、キーの効く場所の要素。キーは、ここにフォーカスがあるときのように押す。 */
const placeOf = ({ press }: Operation, button: Element): Element | null =>
  press === "window" ? document.body : button.closest(`[${press === "owner" ? OWNER_ATTRIBUTE : AREA_ATTRIBUTE}]`);

export async function showWith(screen: string, id: string) {
  cleanup();
  serve(STATE);
  app.keys = keyReport({ [id]: ["f9"] });
  await renderApp();
  await SCREENS[screen]?.();
}

/** 操作 → はじめに見つかった画面。そこでは、場所の中に、押せるボタンがちょうど 1 つある。 */
export const WHERE = new Map<string, string>();
export async function lookOn(screen: string) {
  await showWith(screen, "");
  for (const operation of PRESSED) {
    if (WHERE.has(operation.id)) continue;
    const button = buttonsOf(document, operation.id).find((own) => !own.disabled && own.closest("[inert]") === null);
    const place = button === undefined ? null : placeOf(operation, button);
    if (place !== null && buttonsOf(place, operation.id).length === 1) WHERE.set(operation.id, screen);
  }
}

/** 押して、送ったものと、そのあとの画面の字。 */
export async function after(operation: Operation, how: "click" | "key") {
  await showWith(WHERE.get(operation.id) ?? "", operation.id);
  const button = buttonsOf(document, operation.id).find(
    (own) => !own.disabled && buttonsOf(placeOf(operation, own) ?? own, operation.id).length === 1,
  );
  const place = button === undefined ? null : placeOf(operation, button);
  if (button === undefined || place === null) throw new Error(`${operation.id} のボタンがありません`);
  const area = place.closest(`[${AREA_ATTRIBUTE}]`)?.getAttribute(AREA_ATTRIBUTE) ?? "global";
  const before = requests().length;
  if (how === "click") fireEvent.click(button);
  else {
    fireEvent.keyDown(place, { key: "F9" });
  }
  await act(tick);
  return {
    worksThere: operation.areas.some((own) => own === "global" || own === area),
    sent: requests().slice(before),
    text: document.body.textContent,
    open: Array.from(document.querySelectorAll("[aria-expanded=true]"), (own) => nameOf(own)),
  };
}
