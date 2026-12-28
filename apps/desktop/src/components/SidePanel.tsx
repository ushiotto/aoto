import type { ComponentProps } from "react";
import { BrowserPanel } from "./BrowserPanel";
import { TrackPanel } from "./TrackPanel";

interface Props extends Omit<ComponentProps<typeof TrackPanel>, "host" | "audio" | "assets" | "presets" | "face"> {
  session: ComponentProps<typeof BrowserPanel>["session"] &
    Pick<ComponentProps<typeof TrackPanel>, "assets" | "presets" | "face"> & {
      browser: boolean;
      audio: { status: ComponentProps<typeof TrackPanel>["audio"] };
    };
  /** 欄を開いているトラックか、マスター。 */
  host: ComponentProps<typeof TrackPanel>["host"] | undefined;
  closeBrowser: () => void;
}

/** 画面の右の欄: 音を探す欄か、トラックかマスターの欄 (デバイスチェーンか、音の行き先)。どちらか 1 つだけが出る。 */
export function SidePanel({ session, host, closeBrowser, ...rest }: Props) {
  if (session.browser) {
    return <BrowserPanel session={session} view={rest.view} meters={rest.meters} close={closeBrowser} />;
  }
  if (host === undefined) return null;
  const { audio, assets, presets, face } = session;
  return (
    <TrackPanel
      key={host.id}
      {...rest}
      host={host}
      face={face}
      audio={audio.status}
      assets={assets}
      presets={presets}
    />
  );
}
