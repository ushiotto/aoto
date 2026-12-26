import { useRevealed } from "../hooks/useRevealed";
import type { Carrying } from "../hooks/useCarrying";
import type { Action } from "../logic/action";
import { landingName, pointerOf, type SlotMark } from "../logic/clipMoves";
import { clipTitle, emptyTitle, phaseOf, slotClasses } from "../logic/launch";
import { mapSlot } from "../logic/mapTargets";
import { clipClick, createClip, isRecordedInto, slotAttribute, type Slot, type SlotView } from "../logic/slots";
import type { SlotPhase, SlotState, Track, View } from "../types";
import { OpButton } from "./OpButton";
import { SlotWave } from "./SlotWave";

interface Props {
  view: View;
  track: Track;
  slot: SlotView;
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: boolean;
  carrying: Carrying;
  /** 運んでいるクリップの元か、行き先か。どちらでもなければ null。 */
  mark: SlotMark | null;
  /** 押した。`detail` は、続けて何度めのクリックか。 */
  pressed: (detail: number) => void;
  /** 1 打めから何も鳴っていなかった、空のスロットか。 */
  isIdle: () => boolean;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

/** 状態の印と、読み上げと説明に足す言葉。 */
const PHASES: Readonly<Record<SlotPhase, { mark: string; words: string }>> = {
  queued: { mark: "◷", words: "次の境界で始まる" },
  playing: { mark: "▶", words: "再生中" },
  stopping: { mark: "■", words: "次の境界で止まる" },
};

/** スロット 1 つ: 状態、名前、オーディオクリップなら鳴らす区間の波形。 */
export function SlotButton({
  view,
  track,
  slot,
  active,
  moving,
  selected,
  carrying,
  mark,
  pressed,
  isIdle,
  run,
  select,
}: Props) {
  const { scene, clip } = slot;
  const at = { track: track.id, scene: scene.id };
  const phase = phaseOf(active, clip);
  const state = `${slotClasses(active, clip)}${phase !== null && moving ? " moving" : ""}`;
  const words = phase === null ? "" : PHASES[phase].words;
  const recording = isRecordedInto(view, at);
  const { carry } = carrying;
  const pointer = mark === "lifted" && carry?.dragging === true ? ` ${pointerOf(carry)}` : "";
  return (
    <OpButton
      ref={useRevealed<HTMLButtonElement>(selected)}
      operation="slot_click"
      {...mapSlot(track.id, scene.id)}
      {...slotAttribute(at)}
      className={`clip${clip ? "" : " empty"}${state}${recording ? " recording" : ""}${selected ? " selected" : ""}${mark === null ? "" : ` ${mark}`}${pointer}`}
      aria-label={`${track.name} シーン${slot.number} ${clip?.name ?? (recording ? "録音中" : "空")}`}
      title={clip ? clipTitle(track, clip, words) : emptyTitle(track, active)}
      {...carrying.handlers}
      onPointerDown={(e) => {
        carrying.begin(e, clip, at);
      }}
      onClick={({ detail }) => {
        // ドラッグを離したときのクリックでは、起動しない。
        if (carrying.wasDragged(detail)) return;
        pressed(detail);
        const click = clipClick(track, slot, active);
        if (click?.select === true) select(at);
        if (click) run(click.command);
      }}
      onDoubleClick={() => {
        if (!isIdle()) return;
        select(at);
        run(createClip(at));
      }}
    >
      <SlotWave view={view} clip={clip} />
      {recording && <span aria-hidden="true">●</span>}
      {clip && <span aria-hidden="true">{phase === null ? "▶" : PHASES[phase].mark}</span>}
      {clip && <span className="fit">{clip.name}</span>}
      {mark === "landing" && carry && <span className="fit">{landingName(carry)}</span>}
      {mark === "refused" && <span aria-hidden="true">×</span>}
      {clip?.launch.follow && <span aria-hidden="true">»</span>}
    </OpButton>
  );
}
