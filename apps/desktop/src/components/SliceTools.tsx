import type { SliceHand } from "../hooks/useSliceHand";
import type { Slicing } from "../hooks/useSlicing";
import { OpButton } from "./OpButton";

interface Props {
  slicing: Pick<Slicing, "held" | "hear" | "silent">;
  hand: Pick<SliceHand, "chosen" | "add" | "remove">;
}

const HEARS =
  "選んだ切れ目 (なければ、はじめの) から次までを、ファイルのままの速さと高さで鳴らす (クリップの高さと音量も、トラックのデバイスも通さない)";

/** 切れ目を足す・消す・聞くボタン。 */
export function SliceTools({ slicing: { held, hear, silent }, hand: { chosen, add, remove } }: Props) {
  return (
    <>
      <OpButton
        operation="slice_add"
        aria-label="切れ目を足す"
        disabled={add === null}
        title="選んだ切れ目 (なければ、はじめの) と次のあいだに足す"
        onClick={() => {
          add?.();
        }}
      >
        ＋
      </OpButton>
      <OpButton
        operation="slice_delete"
        aria-label="切れ目を消す"
        disabled={remove === null}
        title={remove === null ? "動かせる切れ目を、先に選ぶ" : "選んだ切れ目を消す"}
        onClick={() => {
          remove?.();
        }}
      >
        ×
      </OpButton>
      <OpButton
        operation="slice_play"
        aria-label="切れ目から次までを聞く"
        disabled={held === null || silent !== null}
        title={silent ?? HEARS}
        onClick={() => {
          hear(chosen);
        }}
      >
        ▶
      </OpButton>
    </>
  );
}
