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

/** 画面の右の欄: 音を探す欄か、トラックかマスターの欄 (デバイスチェーンか、音の行き先)。どちらか 1 つだけが出る。 */
export function SidePanel({ session, host, grip, closeBrowser, ...rest }: Props) {
  if (session.browser) {
    return <BrowserPanel session={session} view={rest.view} meters={rest.meters} grip={grip} close={closeBrowser} />;
  }
  if (host === undefined) return null;
  const { audio, assets, presets, face, sound } = session;
  return (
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
  );
}
