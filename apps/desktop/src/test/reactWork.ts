// React が始めようとしている仕事 (描く、effect) を数えて、片付くまで待てるようにする。
//
// 答えが届いて状態が変わると、React は `setImmediate` で描きはじめる。Testing Library は、`user.*`・`findBy*`・`waitFor` のあとに
// `setTimeout(0)` だけ待つ。どちらが先かは決まっておらず、混んだマシンでは、まだ描いていない画面を読んで落ちる (#233)。
//
// React は、読み込まれたときの `setImmediate` を使い続けるので、setup.ts のいちばん初めに読み込む。
import { vi } from "vitest";

const { setImmediate: soon } = globalThis;
let waiting = 0;

vi.stubGlobal("setImmediate", (run: () => void) => {
  waiting += 1;
  return soon(() => {
    try {
      run();
    } finally {
      waiting -= 1;
    }
  });
});

/** React が、始めようとしている仕事を残らず終えるまで待つ。仕事の中で増えたもの (描いたあとの effect) も。 */
export async function reactRests(): Promise<void> {
  if (waiting === 0) return;
  await new Promise<void>((resolve) => {
    soon(() => {
      resolve();
    });
  });
  await reactRests();
}
