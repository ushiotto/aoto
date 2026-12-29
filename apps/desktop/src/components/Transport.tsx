import { ClickControls } from "./ClickControls";
import { HandControls } from "./HandControls";
import { LaunchChoices } from "./LaunchChoices";
import { LoopControls } from "./LoopControls";
import { PlayButtons, type PlayProps } from "./PlayButtons";
import { Position } from "./Position";
import { PunchControls } from "./PunchControls";
import { Signature } from "./Signature";

/** トランスポートの帯: 再生・停止、演奏を曲に録るボタン、再生位置、拍子、ループ (入・切と範囲)、パンチの範囲、メトロノーム (とその設定)、起動の設定、つまみの動きを書くボタン、上書きを戻すボタン。 */
export function Transport(props: PlayProps) {
  const { view, run } = props;
  const { time_signature: signature, loop, punch, metronome } = view.project.transport;
  const { launch } = view.project;
  return (
    <section className="transport" aria-label="トランスポート">
      <PlayButtons {...props} />
      <Position view={view} />
      <Signature signature={signature} run={run} />
      <LoopControls loop={loop} signature={signature} run={run} />
      <PunchControls punch={punch} signature={signature} run={run}>
        <ClickControls metronome={metronome} run={run}>
          <LaunchChoices launch={launch} run={run} />
          <HandControls view={view} run={run} />
        </ClickControls>
      </PunchControls>
    </section>
  );
}
