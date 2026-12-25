import type { Session } from "../hooks/useSession";
import { playingClip } from "../logic/slots";
import type { View } from "../types";
import { PianoRoll } from "./PianoRoll";
import { Preferences } from "./Preferences";
import { SceneColumn } from "./SceneColumn";
import { StatusBar } from "./StatusBar";
import { TopBar } from "./TopBar";
import { TrackColumn } from "./TrackColumn";
import { Transport } from "./Transport";

interface Props {
  view: View;
  session: Session;
}

/** 1 つの文書の画面: 上の帯、トランスポートの帯、トラックとシーンのマス目、ピアノロール、下の帯。 */
export function Workspace({ view, session }: Props) {
  const { selected, run, runFile, select, sound: audio } = session;
  const { project } = view;
  return (
    <div className="app">
      <TopBar view={view} run={run} runFile={runFile} />
      <Transport view={view} run={run} />

      <main className="session">
        <div className="tracks">
          {project.tracks.map((track, ti) => (
            <TrackColumn
              key={track.id}
              track={track}
              scenes={project.scenes}
              number={ti + 1}
              playing={playingClip(view.runtime, track)}
              selected={selected}
              run={run}
              select={select}
            />
          ))}
        </div>
        <SceneColumn scenes={project.scenes} run={run} />
      </main>

      <PianoRoll project={project} selected={selected} run={run} />

      {session.preferences && (
        <Preferences
          audio={session.audio}
          setAudio={audio.set}
          restartAudio={audio.restart}
          close={() => {
            audio.show(false);
          }}
        />
      )}

      <StatusBar
        status={session}
        audio={session.audio}
        preferences={session.preferences}
        showPreferences={audio.show}
      />
    </div>
  );
}
