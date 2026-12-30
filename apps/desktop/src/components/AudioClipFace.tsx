import { useSlicing, type SliceActions } from "../hooks/useSlicing";
import { clipSoundOf, clipSoundText, toggleClipLoop } from "../logic/clips";
import { keyArea } from "../logic/keyFocus";
import { laneOf, type LanePick } from "../logic/lane";
import { ClipBar } from "./ClipBar";
import { ClipSound, type ClipSoundProps } from "./ClipSound";
import { EnvelopeLane } from "./EnvelopeLane";
import { EnvelopePick } from "./EnvelopePick";
import { OpButton } from "./OpButton";

interface Props extends Omit<ClipSoundProps, "slicing"> {
  lanes: LanePick;
  busy: boolean;
  slices: SliceActions;
}

/** 開いているオーディオクリップ: 起動の設定とループの入り切りの帯、その下に音の状態・波形・つまみ。 */
export function AudioClipFace({ lanes, busy, slices, ...props }: Props) {
  const { view, track, clip, asset, run } = props;
  const slicing = useSlicing({ view, track, clip, asset, slices });
  const { looping } = clip.audio;
  const lane = laneOf(view.project, track, clip, lanes.shown);
  return (
    <section
      ref={slicing.root}
      className="roll"
      tabIndex={-1}
      aria-busy={busy}
      aria-label={`${track.name} ${clip.name} の音`}
      {...keyArea("clip")}
    >
      <ClipBar
        project={view.project}
        track={track}
        clip={clip}
        target={{ track: track.id, clip: clip.id }}
        info={clipSoundText(view.project, clip)}
        run={run}
      >
        <EnvelopePick view={view} track={track} clip={clip} shown={lane?.key ?? null} show={lanes.show} />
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
        <OpButton
          operation="slice_open"
          className={slicing.open ? "slice-door on" : "slice-door"}
          aria-pressed={slicing.open}
          disabled={slicing.why !== null}
          title={slicing.why ?? "音を切れ目で分けて、ドラムのパッドに並べる (下の段で、切れ目を見て決める)"}
          onClick={slicing.toggle}
        >
          スライス
        </OpButton>
      </ClipBar>
      {lane && <EnvelopeLane key={lane.key} view={view} track={track} clip={clip} lane={lane} run={run} />}
      <ClipSound {...props} slicing={slicing} />
    </section>
  );
}
