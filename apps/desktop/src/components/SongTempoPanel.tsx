import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { TempoHand } from "../hooks/useSongTempo";
import type { Action, Alone } from "../logic/action";
import { moveTempo, removeTempo, stepTempoAt, tempoFields, typedTempoAt } from "../logic/songPace";
import type { Project, TempoChange } from "../types";
import { OpButton } from "./OpButton";
import { ValueInput } from "./TextFields";

interface Props {
  project: Project;
  hand: TempoHand;
  run: (action: Action) => void;
}

/** 開いているテンポの変化の欄。曲の行の下に、横 1 行で出る。 */
export function SongTempoPanel({ project, hand, run }: Props) {
  const { open, added, close } = hand;
  return open && <TempoFields project={project} own={open} added={added} run={run} close={close} />;
}

interface TempoFieldsProps extends Omit<Props, "hand"> {
  own: TempoChange;
  /** 置いたばかりなら、すぐにテンポを打てるようにする。 */
  added: boolean;
  close: () => void;
}

function TempoFields({ project, own, added, run, close }: TempoFieldsProps) {
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const ref = useFocusOnMount<HTMLElement>(!added);
  const { at } = own;
  const { place, bpm, on } = tempoFields(project, own);
  const typed = (alone: Alone["alone"] | null) =>
    alone &&
    ((ends: Omit<Alone, "alone">) => {
      run({ alone, ...ends });
    });
  return (
    <section
      ref={ref}
      tabIndex={-1}
      className="scene-follow-panel song-signature-panel"
      aria-label="テンポの変化の設定"
      {...target}
    >
      <strong>{place} からのテンポ</strong>
      <OpButton
        operation="song_tempo_down"
        aria-label="ここからのテンポを下げる"
        onClick={() => {
          run(stepTempoAt(at, -1));
        }}
      >
        −
      </OpButton>
      <ValueInput
        label="ここからのテンポ"
        value={bpm}
        on={on}
        focused={added}
        read={(text) => typed(typedTempoAt(at, text))}
      />
      <span className="dim">BPM</span>
      <OpButton
        operation="song_tempo_up"
        aria-label="ここからのテンポを上げる"
        onClick={() => {
          run(stepTempoAt(at, 1));
        }}
      >
        ＋
      </OpButton>
      <span title="小節:拍:tick か、曲の頭からの拍">
        位置 <ValueInput label="テンポの変わる位置" value={place} on={on} read={(text) => typed(moveTempo(at, text))} />
      </span>
      <OpButton
        operation="song_tempo_remove"
        onClick={() => {
          run(removeTempo(at));
        }}
      >
        消す
      </OpButton>
      <OpButton operation="song_tempo_close" className="panel-close" aria-label="欄を閉じる" onClick={close}>
        ×
      </OpButton>
    </section>
  );
}
