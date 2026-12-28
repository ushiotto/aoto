// 混んだマシンでも、画面が描き終わる前に読まないこと (src/test/reactWork.ts)。
import { waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";

/** React のように、次の仕事を足しながら `ms` ミリ秒続く仕事。Testing Library がもともと待つ `setTimeout(0)` より、ずっと長い。 */
function work(ms: number) {
  const end = performance.now() + ms;
  const done = vi.fn<() => void>();
  const step = () => {
    if (performance.now() < end) setImmediate(step);
    else done();
  };
  setImmediate(step);
  return done;
}

test("what Testing Library waits for ends only after the work React has begun, however long it takes", async () => {
  const done = work(50);
  await waitFor(() => {});
  expect(done).toHaveBeenCalledOnce();
});
