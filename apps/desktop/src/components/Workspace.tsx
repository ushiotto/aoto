import { useMeterFeed } from "../hooks/useMeters";
import type { Session } from "../hooks/useSession";
import { playingClip } from "../logic/slots";
import type { View } from "../types";
import { PianoRoll } from "./PianoRoll";
import { Preferences } from "./Preferences";
import { SceneColumn } from "./SceneColumn";
import { StatusBar } from "./StatusBar";
import { TopBar } from "./TopBar";
import { TrackColumn } from "./TrackColumn";

interface Props {
  view: View;
  session: Session;
}

/** 1 つの文書の画面: 上の帯、トラックとシーンのマス目、ピアノロール、下の帯。 */
export function Workspace({ view, session }: Props) {
  const { selected, run, runFile, select, sound: audio } = session;
  const { project } = view;
  const meters = useMeterFeed();
  return (
    <div className="app">
      <TopBar view={view} run={run} runFile={runFile} />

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
              meters={meters}
              run={run}
              select={select}
            />
          ))}
        </div>
        <SceneColumn scenes={project.scenes} master={project.master} meters={meters} run={run} />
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
