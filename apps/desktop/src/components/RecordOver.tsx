import type { TakeActions } from "../hooks/useTakes";
import { slotOf } from "../logic/slots";
import type { Clip } from "../types";
import { RecordNotes, type RecordNotesProps } from "./RecordNotes";

export interface RecordOverProps extends Pick<RecordNotesProps, "view" | "track" | "noteGrid" | "run"> {
  clip: Pick<Clip, "id">;
  takes: Pick<TakeActions, "record" | "unstarted">;
}

/**
 * 開いているノートのクリップに、弾いた音を重ねて録るボタン。録音の対象にしたトラックだけに出す。曲に置いたクリップには録れない:
 * 録音は、スロットだけを名指せる。
 */
export function RecordOver({ clip, ...rest }: RecordOverProps) {
  const at = slotOf(rest.view.project, clip.id);
  return at !== null && rest.track.strip.armed && <RecordNotes {...rest} at={at} label="重ねて録る" />;
}

/** 重ねて録り始められなかった理由。 */
export function NotRecordedOver({ view, clip, takes }: Pick<RecordOverProps, "view" | "clip" | "takes">) {
  const at = slotOf(view.project, clip.id);
  const unstarted = at && takes.unstarted(view, at);
  return (
    unstarted !== null && (
      <p className="error" role="alert">
        {unstarted}
      </p>
    )
  );
}
