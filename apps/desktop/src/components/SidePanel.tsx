import type { ComponentProps } from "react";
import type { FoundGrip } from "../hooks/useFoundDrag";
import { BrowserPanel } from "./BrowserPanel";
import { TrackPanel } from "./TrackPanel";

interface Props extends Omit<
  ComponentProps<typeof TrackPanel>,
  "host" | "audio" | "assets" | "presets" | "face" | "hear"
> {
  session: ComponentProps<typeof BrowserPanel>["session"] &
    Pick<ComponentProps<typeof TrackPanel>, "assets" | "presets" | "face"> & {
      browser: boolean;
      audio: { status: ComponentProps<typeof TrackPanel>["audio"] };
      sound: { send: ComponentProps<typeof TrackPanel>["hear"] };
    };
  /** 欄を開いているトラックか、マスター。 */
  host: ComponentProps<typeof TrackPanel>["host"] | undefined;
  /** 音を探す欄の一覧から、音を運ぶこと。 */
  grip: FoundGrip;
  closeBrowser: () => void;
}

/**
 * 画面の右の欄: 音を探す欄と、その右に、トラックかマスターの欄 (デバイスチェーンか、音の行き先)。広い窓では並び、狭い窓では、開いているのは
 * どちらか 1 つ (src/logic/sides.ts)。並びの場所は決まっているので、片方を開け閉めしても、もう片方は作り直されない。
 */
export function SidePanel({ session, host, grip, closeBrowser, ...rest }: Props) {
  const { browser, audio, assets, presets, face, sound } = session;
  return (
    <>
      {browser && (
        <BrowserPanel session={session} view={rest.view} meters={rest.meters} grip={grip} close={closeBrowser} />
      )}
      {host !== undefined && (
        <TrackPanel
          key={host.id}
          {...rest}
          host={host}
          face={face}
          audio={audio.status}
          assets={assets}
          presets={presets}
          hear={sound.send}
        />
      )}
    </>
  );
}
