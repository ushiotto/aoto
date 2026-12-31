// コマンドが断られたときに、画面が言うこと: 下の帯に日本語の理由、ポインターを重ねると、CLI が出すのと同じ英語の文も。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, renderApp, serve } from "./appHarness";
import { project, track, view } from "./fixtures";

vi.mock(import("../api"));

const refused = (of: number) =>
  ({
    kind: "rejected",
    message: `track ${of} would feed itself`,
    why: { name: "routing", of: { name: "loop", of } },
  }) as const;

beforeEach(() => {
  serve(view({ project: project({ tracks: [track({ id: 10, name: "Bass" })] }) }));
});

test("the strip says why in Japanese, with the name on the screen, and keeps the English in its title", async () => {
  const user = await renderApp();
  answering(refused(10));
  await user.click(screen.getByRole("button", { name: "テンポを上げる" }));
  const text = "「Bass」の音が、自分に戻ってきます。出力・センド・コンプレッサーの鍵は、輪にできません";
  const line = await screen.findByText(text);
  expect(line.classList.contains("error")).toBe(true);
  expect(line.title).toBe(`${text}\ntrack 10 would feed itself`);
});
