import { bounceable, BOUNCE_RATES, parseTurns, type BounceChoices, type BounceRate } from "../logic/bounceOrder";
import type { Track, View } from "../types";
import { Choice } from "./Choice";
import { NumberField } from "./NumberField";
import { OpButton } from "./OpButton";
import { Pick } from "./Pick";

interface Props {
  choices: BounceChoices;
  choose: (change: Partial<BounceChoices>) => void;
}

const WHATS = ["song", "clip"] as const;
const WHAT_NAMES = { song: "曲の配置すべて", clip: "クリップ 1 つ" } as const;
const KEEP =
  "もとのトラックは、オフにして残します (ほかのトラックの鍵なら、ミュートして)。MIDI の割り当ても、もとに残ります";
const REMOVE =
  "もとのトラックを消します。MIDI の割り当ても消え、ほかのクリップへ移るフォローアクションは引き継ぎません (Undo 1 回で戻ります)";

/** 何を書くか。クリップなら、何周ぶんか。 */
export function BounceWhatFields({ view, track, choices, choose }: Props & { view: View; track: Track }) {
  return (
    <>
      <div className="export-row">
        <span className="dim">書くもの</span>
        <Choice
          label="書くもの"
          value={choices.what}
          options={WHATS}
          labels={WHAT_NAMES}
          onChange={(what) => {
            choose({ what });
          }}
        />
        {choices.what === "clip" && choices.scene !== null && (
          <Pick
            label="クリップ"
            value={String(choices.scene)}
            options={bounceable(track, view).map(({ scene, name }) => ({ value: String(scene), label: name }))}
            onPick={(scene) => {
              choose({ scene: Number(scene) });
            }}
          />
        )}
      </div>
      {choices.what === "clip" && (
        <div className="export-row">
          <span className="dim">鳴らす</span>
          <NumberField
            label="鳴らす周の数"
            unit="周"
            value={choices.turns}
            view={view}
            parse={parseTurns}
            onChange={(turns) => {
              choose({ turns });
            }}
          />
          <OpButton
            operation="bounce_settled"
            className={choices.settled ? "on" : undefined}
            aria-pressed={choices.settled}
            onClick={() => {
              choose({ settled: !choices.settled });
            }}
          >
            最後の 1 周だけ
          </OpButton>
          <span className="dim">
            {choices.settled
              ? "前の周の余韻が頭に重なった、つなぎめなく回るループ"
              : "無音から鳴らし、終わりの余韻は入りません"}
          </span>
        </div>
      )}
    </>
  );
}

const rateNames = (output: number | null): Readonly<Record<BounceRate, string>> => ({
  output: output === null ? "出力と同じ" : `出力と同じ (${output / 1000} kHz)`,
  "44100": "44.1 kHz",
  "48000": "48 kHz",
  "88200": "88.2 kHz",
  "96000": "96 kHz",
});

/** もとのトラックをどうするかと、サンプルレート。 */
export function BounceMore({ choices, output, choose }: Props & { output: number | null }) {
  return (
    <>
      <div className="export-row">
        <span className="dim">もと</span>
        <OpButton
          operation="bounce_replace"
          className={choices.replace ? "on" : undefined}
          aria-pressed={choices.replace}
          onClick={() => {
            choose({ replace: !choices.replace });
          }}
        >
          もとのトラックを消す
        </OpButton>
        <span className="dim">{choices.replace ? REMOVE : KEEP}</span>
      </div>
      <div className="export-row">
        <span className="dim">形式</span>
        <Choice
          label="バウンスのサンプルレート"
          value={choices.rate}
          options={BOUNCE_RATES}
          labels={rateNames(output)}
          onChange={(rate) => {
            choose({ rate });
          }}
        />
        <span className="dim">32 bit float</span>
      </div>
    </>
  );
}
