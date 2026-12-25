import { useTurn, type Grasp } from "../hooks/useTurn";
import type { Action } from "../logic/action";
import { keyOwner } from "../logic/keyFocus";
import { resetKnob, sendKey } from "../logic/knobs";
import { setSend, togglePre } from "../logic/routing";
import type { Track, TrackSend } from "../types";
import { OpButton } from "./OpButton";
import { ParamDial } from "./ParamDial";

interface Props {
  track: Track;
  send: TrackSend;
  /** 宛先の名前 (`09 Room`)。 */
  to: string;
  run: (action: Action) => void;
  grasp: Grasp;
  remove: () => void;
}

/** センド 1 つ: 量のつまみ、前から送るか、消すボタン。 */
export function SendRow({ track, send, to, run, grasp, remove }: Props) {
  const owner = sendKey(track.id, send.to);
  const turning = useTurn(owner, grasp);
  const label = `${track.name} から ${to} へのセンド`;
  return (
    <li className="send" {...keyOwner(owner)}>
      <ParamDial
        param="level_db"
        caption={to}
        value={send.level_db}
        turning={turning}
        label={label}
        map={{ type: "send_level", track: { id: track.id }, to: { id: send.to } }}
        set={(level) => {
          run(setSend(track.id, send.to, level));
        }}
        reset={() => {
          run(resetKnob(owner, "level_db"));
        }}
      />
      <OpButton
        operation="send_pre"
        className="send-pre"
        aria-label={`${label}を、ストリップの前から送る`}
        aria-pressed={send.pre}
        title={
          send.pre
            ? "Pre: 音量・パン・ミュートの前から送っている (ミュートしても鳴る)。押すと Post"
            : "Post: 音量・パン・ミュートのあとから送っている。押すと Pre"
        }
        onClick={() => {
          run(togglePre(track.id, send.to));
        }}
      >
        {send.pre ? "Pre" : "Post"}
      </OpButton>
      <OpButton
        operation="send_remove"
        className="send-remove"
        aria-label={`${label}を消す`}
        title="センドを消す (Undo で戻せる)"
        onClick={remove}
      >
        ×
      </OpButton>
    </li>
  );
}
