import { PianoRoll } from "./components/PianoRoll";
import { SceneColumn } from "./components/SceneColumn";
import { StatusBar } from "./components/StatusBar";
import { TopBar } from "./components/TopBar";
import { TrackColumn } from "./components/TrackColumn";
import { useSession } from "./hooks/useSession";
import { playingClip } from "./logic/slots";

export function App() {
  const { view, last, selected, run, runFile, select } = useSession();

  if (!view) return <div className="loading">{last.error ?? "loading…"}</div>;
  const { project } = view;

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
              run={run}
              select={select}
            />
          ))}
        </div>
        <SceneColumn scenes={project.scenes} run={run} />
      </main>

      <PianoRoll project={project} selected={selected} run={run} />

      <StatusBar last={last} />
    </div>
  );
}
