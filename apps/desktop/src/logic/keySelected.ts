// 選んでいるスロットの、クリップ・シーン・トラックへの操作のキー。することは、画面のボタンと同じ。
import type { Action } from "./action";
import type { CommandType, Context } from "./keyPress";
import { selected, type Sends } from "./keyRow";
import { activeSlots } from "./launch";
import { toggleArm, toggleMute, toggleOff, toggleSolo } from "./mixer";
import { chosenSlot, clipClick, slotAt } from "./slots";
import { launchScene } from "./trackCommands";

type Found = NonNullable<ReturnType<typeof slotAt>>;
type Shown = NonNullable<Context["state"]["view"]>;

/** 選んでいるスロットから、送るものを作る。選んでいなければ、何もしない。 */
const onSelected = (commands: readonly CommandType[], build: (found: Found, view: Shown) => Action | null): Sends => ({
  kind: "actions",
  commands,
  build: ({ state }) => {
    const { view } = state;
    const at = chosenSlot(state.selected);
    const found = view === null || at === null ? null : slotAt(view.project, at);
    const action = view === null || found === null ? null : build(found, view);
    return action === null ? [] : [action];
  },
});

const LAUNCH_SLOT = onSelected(
  ["clip_launch", "track_stop", "track_stop_now"],
  ({ track, slot }, view) => clipClick(track, slot, activeSlots(view, track))?.command ?? null,
);
const LAUNCH_SCENE = onSelected(["scene_launch"], ({ slot }) => launchScene(slot.scene));
const MUTE = onSelected(["track_set_mute"], ({ track }) => toggleMute(track));
const SOLO = onSelected(["track_set_solo"], ({ track }) => toggleSolo(track));
const OFF = onSelected(["track_set_off"], ({ track }) => toggleOff(track));
const ARM = onSelected(["track_set_arm"], ({ track }) => toggleArm(track));

/** 選んでいるスロットの行。 */
export const SELECTED = [
  selected("slot_click", "クリップを起動して開く / 空のスロットで止める (もう一度で、いますぐ)", LAUNCH_SLOT),
  selected("scene_launch", "シーンを鳴らす", LAUNCH_SCENE),
  selected("track_mute", "トラックをミュートする・戻す", MUTE),
  selected("track_solo", "トラックをソロにする・戻す", SOLO),
  selected("track_off", "トラックをオフにする (音も計算も止める)・戻す", OFF),
  selected("track_arm", "トラックを、MIDI の入力と録音の対象にする・外す", ARM),
] as const;
