import { clipSoundOf, clipSoundText, toggleClipLoop } from "../logic/clips";
import { keyArea } from "../logic/keyFocus";
import { ClipBar } from "./ClipBar";
import { ClipSound, type ClipSoundProps } from "./ClipSound";
import { OpButton } from "./OpButton";

/** 開いているオーディオクリップ: 起動の設定とループの入り切りの帯、その下に音の状態・波形・つまみ。 */
export function AudioClipFace(props: ClipSoundProps) {
  const { view, track, clip, run } = props;
  const { looping } = clip.audio;
  return (
    <section className="roll" tabIndex={-1} aria-label={`${track.name} ${clip.name} の音`} {...keyArea("clip")}>
      <ClipBar
        track={track}
        clip={clip}
        target={{ track: track.id, clip: clip.id }}
        info={clipSoundText(view.project, clip)}
        run={run}
      >
        <OpButton
          operation="clip_loop"
          className={looping ? "on" : undefined}
          aria-pressed={looping}
          title="音の中の範囲を、クリップの終わりまでくり返す"
          onClick={() => {
            run(toggleClipLoop(clip.id, clipSoundOf(view.project, clip)));
          }}
        >
          ループ
        </OpButton>
      </ClipBar>
      <ClipSound {...props} />
    </section>
  );
}
