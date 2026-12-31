import { fromLoop, parseBars, positionText, WHATS, type ExportChoices } from "../logic/exportOrder";
import { formatSignature, parsePosition } from "../logic/transport";
import type { SceneId, View } from "../types";
import { Choice } from "./Choice";
import { NumberField, settling } from "./NumberField";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";
import { ValueInput } from "./TextFields";
import { meterOf, signatureAtStart } from "../logic/timed";

interface Props {
  view: View;
  choices: ExportChoices;
  choose: (change: Partial<ExportChoices>) => void;
}

const WHAT_NAMES = { song: "曲", scene: "シーン", playing: "いま鳴っているもの" } as const;
/** 曲の範囲の、片方の端。空なら、曲の頭・終わり。 */
function EndField({ side, label, view, choices, choose }: Props & { side: "from" | "to"; label: string }) {
  const meter = meterOf(view.project);
  const text = positionText(choices[side], meter);
  return (
    <ValueInput
      label={label}
      value={text}
      on={`${JSON.stringify(choices[side])} ${formatSignature(signatureAtStart(view.project))}`}
      read={(typed) => {
        const at = typed.trim() === "" ? null : parsePosition(typed);
        if (at === null && typed.trim() !== "") return null;
        return settling(view, () => {
          choose({ [side]: at });
        });
      }}
    />
  );
}

function SongRange(props: Props) {
  const { view, choices, choose } = props;
  return (
    <div className="export-row">
      <span className="dim">範囲</span>
      <EndField {...props} side="from" label="書き出す範囲の始まり" />
      <span className="dim">–</span>
      <EndField {...props} side="to" label="書き出す範囲の終わり" />
      <OpButton
        operation="export_loop"
        onClick={() => {
          choose(fromLoop(view.project.transport.loop));
        }}
      >
        ループの範囲
      </OpButton>
      <OpButton
        operation="export_whole"
        disabled={choices.from === null && choices.to === null}
        onClick={() => {
          choose({ from: null, to: null });
        }}
      >
        全体
      </OpButton>
      <span className="dim">小節:拍。空なら、曲の頭・終わり</span>
    </div>
  );
}

/** 何を、どこからどこまで書き出すか。 */
export function ExportWhatFields({ scene, ...props }: Props & { scene: SceneId | null }) {
  const { view, choices, choose } = props;
  return (
    <>
      <div className="export-row">
        <span className="dim">書き出すもの</span>
        <Choice
          label="書き出すもの"
          value={choices.what}
          options={WHATS}
          labels={WHAT_NAMES}
          onChange={(what) => {
            choose({ what });
          }}
        />
        {choices.what === "scene" && (
          <Pick
            label="シーン"
            value={String(scene)}
            options={view.project.scenes.map(({ id, name }, index) => ({
              value: String(id),
              label: `${index + 1} ${name}`,
            }))}
            onPick={(id) => {
              choose({ scene: Number(id) });
            }}
          />
        )}
        {choices.what !== "song" && (
          <NumberField
            label="書き出す長さ"
            unit="小節"
            value={choices.bars}
            view={view}
            parse={parseBars}
            onChange={(bars) => {
              choose({ bars });
            }}
          />
        )}
      </div>
      {choices.what === "song" && <SongRange {...props} />}
    </>
  );
}
