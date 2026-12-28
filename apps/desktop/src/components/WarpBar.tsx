import type { ReactNode } from "react";
import type { Submit } from "../hooks/useDrafts";
import type { Action, ScreenCommand } from "../logic/action";
import type { SoundClip } from "../logic/clips";
import { warpFace } from "../logic/warpFace";
import { scaleWarp, setWarpBars, setWarpTempo, toggleWarp, type WarpAt } from "../logic/warpCommands";
import type { Asset, Project } from "../types";
import { OpButton } from "./OpButton";
import { ValueInput } from "./TextFields";

interface Props {
  project: Project;
  at: WarpAt;
  clip: SoundClip;
  asset: Asset;
  run: (action: Action) => void;
  /** ワープを入れてあるあいだの、マーカーの読みとボタンと、波形の拡大のボタン。 */
  children?: ReactNode;
}

/** ワープの帯: 入り切りと、もとのテンポ (BPM か、区間の小節の数で)。もとのテンポをまだ決めていなければ、小節の数だけを聞く。 */
export function WarpBar({ project, at, clip, asset, run, children }: Props) {
  const { on, tempo, bars, about } = warpFace(project, clip, asset);
  /** 打った文字から作った操作を送る。読めなければ null。 */
  const send = (alone: ScreenCommand | null): Submit | null =>
    alone &&
    ((ends) => {
      run({ alone, ...ends });
    });
  return (
    <div className="warp-bar">
      <OpButton
        operation="clip_warp"
        className={on ? "on" : undefined}
        aria-pressed={on}
        disabled={tempo === null}
        title={
          tempo === null
            ? "先に、鳴らす区間が何小節かを書く (音からは、自動で見つけない)"
            : "音を、曲のテンポに合わせて伸び縮みさせる。高さは変わらない"
        }
        onClick={() => {
          run(toggleWarp(at));
        }}
      >
        ワープ
      </OpButton>
      <label title="鳴らす区間は、いまの拍子で何小節か。もとのテンポが、ここから決まる (クリップの長さは変わらない)">
        区間{" "}
        <ValueInput
          on={about.bars}
          label="鳴らす区間の小節の数"
          value={bars ?? ""}
          read={(typed) => send(setWarpBars(at, typed))}
        />{" "}
        小節
      </label>
      {tempo === null ? (
        <span className="dim fit">書くと、曲のテンポについてくる</span>
      ) : (
        <>
          <label className="warp-tempo" title="音のもとのテンポ (最初から最後のマーカーまでの平均)">
            もとのテンポ{" "}
            <ValueInput
              on={about.tempo}
              label="音のもとのテンポ (BPM)"
              value={tempo}
              read={(typed) => send(setWarpTempo(at, typed))}
            />{" "}
            BPM
          </label>
          <OpButton
            operation="warp_halve"
            aria-label="もとのテンポを半分にする"
            title="もとのテンポを半分にする (倍に読み違えたとき)"
            onClick={() => {
              run(scaleWarp(at, "halve"));
            }}
          >
            ÷2
          </OpButton>
          <OpButton
            operation="warp_double"
            aria-label="もとのテンポを 2 倍にする"
            title="もとのテンポを 2 倍にする (半分に読み違えたとき)"
            onClick={() => {
              run(scaleWarp(at, "double"));
            }}
          >
            ×2
          </OpButton>
        </>
      )}
      <div className="spacer" />
      {children}
    </div>
  );
}
