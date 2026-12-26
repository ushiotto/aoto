// 出てきたばかりの部品を押しても、その押しは放されない: 終わったドラッグの片付けが、次の押しに当たらない。
import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { usePointerHold } from "../hooks/usePointerHold";

/** 出てきたとたんに (描いたあとの effect が走るより先に) 押す。 */
const pressAtOnce = (element: HTMLElement | null) => {
  if (element) fireEvent.pointerDown(element, { pointerId: 5 });
};

function Pressed({ moved }: { moved: () => void }) {
  const [held, setHeld] = useState(false);
  const end = () => {
    setHeld(false);
  };
  const { take, handlers } = usePointerHold(held, { move: moved, drop: end, lost: end, cancel: end });
  return (
    <p
      ref={pressAtOnce}
      {...handlers}
      onPointerDown={(e) => {
        setHeld(take(e));
      }}
    >
      つかむ
    </p>
  );
}

test("a press in the moment its part appears is held like any other", () => {
  const moved = vi.fn<() => void>();
  render(<Pressed moved={moved} />);
  const part = screen.getByText("つかむ");
  fireEvent.pointerMove(part, { pointerId: 5 });
  expect(moved).toHaveBeenCalledTimes(1);
  // 離したあとは、もう届かない。
  fireEvent.pointerUp(part, { pointerId: 5 });
  fireEvent.pointerMove(part, { pointerId: 5 });
  expect(moved).toHaveBeenCalledTimes(1);
});
