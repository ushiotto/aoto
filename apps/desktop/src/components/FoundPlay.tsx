import { useKeyNames } from "../hooks/useKeys";
import { usePeak, type MeterFeed } from "../hooks/useMeters";
import type { Previewing } from "../hooks/usePreview";
import { levelText } from "../logic/preview";
import { plain } from "../logic/plainText";
import type { Preview } from "../types";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

/** 選んだ音を、取り込まずに鳴らす・止めるボタン。鳴らせないときは、わけがポインターを重ねると出る (下にも出ている)。 */
export function FoundPlay({ name, hear: { going, why, play, stop } }: { name: string; hear: Previewing }) {
  const { shortcutOf } = useKeyNames();
  return (
    <OpButton
      operation={going ? "sound_stop" : "sound_play"}
      className={going ? "found-play on" : "found-play"}
      aria-label={going ? `${name} を止める` : `${name} を鳴らす`}
      title={
        why ?? (going ? `止める (${shortcutOf("sound_stop")})` : `取り込まずに鳴らす (${shortcutOf("sound_play")})`)
      }
      disabled={why !== null}
      onClick={going ? stop : play}
    >
      {going ? "■" : "▶"}
    </OpButton>
  );
}

/** 曲のどこから鳴るか (待っているあいだ) と、鳴らした音の、ここまでに読んだピークと、超えた数と、途切れた回数。 */
export function FoundPeak({ preview, path, meters }: { preview: Preview; path: string; meters: MeterFeed }) {
  const peak = usePeak(meters, preview, path);
  return (
    peak !== null && (
      <output className="dim fit" title={peak}>
        {peak}
      </output>
    )
  );
}

/** 鳴らす大きさと、「選んだら鳴らす」と、止まったわけ・鳴らせないわけ。 */
export function FoundSettings({ hear: { preview, why, said, step, toggle, follow } }: { hear: Previewing }) {
  if (preview === null) return null;
  const told = why === null ? said : { text: why, full: why };
  return (
    <>
      <div className="found-level">
        <Stepper
          operation="sound_level"
          name="大きさ"
          label="取り込む前の音を鳴らす大きさ"
          value={levelText(preview)}
          onStep={step}
        />
        <OpButton
          operation="sound_follow_tempo"
          className={preview.settings.follow_tempo === true ? "fit on" : "fit"}
          aria-pressed={preview.settings.follow_tempo === true}
          title="次に鳴らす音から、曲のテンポに合わせて伸び縮みさせる (高さは変わらない)。曲が動いていれば、起動と同じ境界から鳴る。テンポの分からない音は、もとの速さで、次の拍から鳴る"
          onClick={follow}
        >
          曲に合わせる
        </OpButton>
        <OpButton
          operation="sound_on_choosing"
          className={preview.settings.on_choosing ? "fit on" : "fit"}
          aria-pressed={preview.settings.on_choosing}
          title="一覧で音を選んだら、すぐに鳴らす"
          onClick={toggle}
        >
          選んだら鳴らす
        </OpButton>
      </div>
      {told !== null && (
        <p className="error" role="alert" title={plain(told.full)}>
          {plain(told.text)}
        </p>
      )}
    </>
  );
}
