// 波形の拡大のテストの土台: ホイールとピンチ。幅は 480 px。
import { fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";

export const stage = () => {
  const found = document.querySelector(".wave-stage") ?? document.body;
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 112));
  return found;
};
/** ホイールを回す。欄の既定の動きを止めたら false。 */
export const wheel = (init: WheelEventInit) => fireEvent.wheel(stage(), { clientX: 240, ...init });
/** `x` を中心に、2 倍に拡大する (1 度に進むのは、√2 倍まで)。 */
export const closer = (x = 240) => {
  wheel({ clientX: x, deltaY: -500, ctrlKey: true });
  wheel({ clientX: x, deltaY: -500, ctrlKey: true });
};
export const sight = () => document.querySelector(".wave-sight output")?.textContent;
export const handle = (name: string) => screen.getByRole("slider", { name: `Loops Break ${name}` });
/** WebKit の、ピンチの知らせ。既定の動きを止めたら true。 */
export const pinch = (type: string, scale: number) => {
  const event = Object.assign(new Event(type, { bubbles: true, cancelable: true }), { scale, clientX: 240 });
  fireEvent(stage(), event);
  return event.defaultPrevented;
};
/** 全体を見ているあいだは、言うことがない。 */
export const WHOLE = undefined;
export const HALF = "250 ms〜750 ms だけを表示中 (音の全体は 1 s。「全体」で戻る)";
export const flags = () => document.querySelector(".marker-flags")?.getAttribute("d");
