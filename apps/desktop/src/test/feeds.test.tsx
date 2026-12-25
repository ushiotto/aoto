// 来る音の一覧: 見えていない続きがある側を、一覧の端の線 (data-more) で伝える。
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { Feeds } from "../components/Feeds";
import { bus } from "./fixtures";

const FEEDS = [1, 2, 3].map((id) => ({ id, text: `0${id} T`, depth: 0 }));

test("the list says where it goes on, from the start and after every scroll", () => {
  // jsdom は並べないので、高さを決めておく: 3 行のうち 1 行ぶんが見える。
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(30);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(10);
  render(<Feeds bus={bus("return")} feeds={FEEDS} />);
  const list = screen.getByRole("list", { name: "Room の送り元" });
  expect(list.dataset["more"]).toBe("below");
  fireEvent.scroll(list, { target: { scrollTop: 10 } });
  expect(list.dataset["more"]).toBe("both");
  fireEvent.scroll(list, { target: { scrollTop: 20 } });
  expect(list.dataset["more"]).toBe("above");
  vi.restoreAllMocks();
});
