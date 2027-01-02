import { act, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { Moving, useMoved } from "../hooks/useMoving";
import { createMovingFeed } from "../logic/moving";

const PAN = { type: "track_mix", param: "pan" } as const;

it("線が動かしている部品だけが、値の変わったときにだけ描き直される", () => {
  const feed = createMovingFeed();
  const drawn = { 1: 0, 2: 0 };
  function Part({ track }: { track: 1 | 2 }) {
    const value = useMoved({ ...PAN, track: { id: track } });
    drawn[track] += 1;
    return <output>{String(value)}</output>;
  }
  render(
    <Moving value={{ document: "a", feed }}>
      <Part track={1} />
      <Part track={2} />
    </Moving>,
  );
  const put = (change: Parameters<typeof feed.put>[0]) => {
    act(() => {
      feed.put(change);
    });
  };
  put({ document: "a", list: 1, targets: [{ track: 1, target: PAN }], values: [0.5] });
  expect(screen.getAllByRole("status").map((own) => own.textContent)).toEqual(["0.5", "null"]);
  put({ document: "a", list: 1, values: [0.5] });
  put({ document: "a", list: 9, values: [1] });
  expect(drawn).toEqual({ 1: 2, 2: 1 });
});
