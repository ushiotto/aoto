import { useRef } from "react";
import type { Session } from "../hooks/useSession";
import { useMeterFeed } from "../hooks/useMeters";
import type { View } from "../types";
import { Desk } from "./Desk";
import { Footer } from "./Footer";
import { PrefsPane } from "./PrefsPane";
import { TopBar } from "./TopBar";
import { Transport } from "./Transport";

interface Props {
  view: View;
  session: Session;
}

/** ダイアログのうしろの画面。ダイアログが出ているあいだ、操作できない (`inert`)。 */
export function Front({ view, session }: Props) {
  const { run, runFile } = session;
  const meters = useMeterFeed(session.sound.send);
  const opener = useRef<HTMLButtonElement>(null);
  return (
    <div className="app" inert={session.modal}>
      <TopBar view={view} run={run} runFile={runFile} song={session.song} showSong={session.showSong} />
      <Transport view={view} run={run} performing={session.takes.performing} />

      <Desk
        view={view}
        session={session}
        meters={meters}
        closeBrowser={() => {
          opener.current?.focus();
          session.showBrowser(false);
        }}
      />

      {session.preferences && <PrefsPane view={view} session={session} />}

      <Footer view={view} session={session} meters={meters} browserOpener={opener} />
    </div>
  );
}
