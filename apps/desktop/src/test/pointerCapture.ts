// jsdom にはポインターキャプチャが無い。ドラッグのテストでは、つかむ・放すが呼ばれることだけが要る。
// src/test/setup.ts が、どの要素にもこの 3 つを付ける。テストは、呼ばれたことをここから確かめる。
import { vi } from "vitest";

export const setPointerCapture = vi.fn<Element["setPointerCapture"]>();
/** つかんだままだと答える (ブラウザは、要素が消えると自分で放す。ここでは、画面が放すことを確かめたい)。 */
export const hasPointerCapture = vi.fn<Element["hasPointerCapture"]>(() => true);
export const releasePointerCapture = vi.fn<Element["releasePointerCapture"]>();
