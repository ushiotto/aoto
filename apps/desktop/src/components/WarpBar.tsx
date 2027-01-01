import type { ReactNode } from "react";
import type { Submit } from "../hooks/useDrafts";
import type { Action, ScreenCommand } from "../logic/action";
import type { SoundClip } from "../logic/clips";
import { warpFace } from "../logic/warpFace";
import { setWarpBars, toggleWarp, type WarpAt } from "../logic/warpCommands";
import type { Asset, View } from "../types";
import { OpButton } from "./OpButton";
import { ValueInput } from "./TextFields";
import { WarpTempo } from "./WarpTempo";

interface Props {
  view: View;
  at: WarpAt;
  clip: SoundClip;
  asset: Asset;
  run: (action: Action) => void;
  /** ワープを入れてあるあいだの、マーカーの読みとボタンと、波形の拡大のボタン。 */
  children?: ReactNode;
}

/** ワープの帯: 入り切りと、もとのテンポ (BPM か、区間の小節の数で)。もとのテンポをまだ決めていなければ、小節の数を聞き、音から聞こえたテンポを言う。 */
export function WarpBar({ view, at, clip, asset, run, children }: Props) {
  const { on, tempo, bars, about } = warpFace(view.project, clip, asset);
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
            ? "先に、鳴らす区間が何小節かを書くか、聞こえたテンポを使う"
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
      <WarpTempo
        view={view}
        at={at}
        clip={clip}
        asset={asset.id}
        tempo={tempo}
        about={about.tempo}
        send={send}
        run={run}
      />
      <div className="spacer" />
      {children}
    </div>
  );
}
