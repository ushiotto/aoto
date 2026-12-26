import { chordReading, scaleReading } from "../logic/noteDevices";
import type { Device } from "../types";

/** スケールの中の音 (1 オクターブの鍵) と、コードが足す音。つまみを開いていなくても見える。 */
export function NoteReading({ device, prefix }: { device: Device; prefix: string }) {
  if (device.kind === "chord") return <p className="device-note">{chordReading(device)}</p>;
  if (device.kind !== "scale") return null;
  const { keys, text } = scaleReading(device);
  return (
    <figure className="scale-keys" aria-label={`${prefix} の音`}>
      <div className="scale-octave" aria-hidden="true">
        {keys.map(({ name, place }) => (
          <span key={name} className={`scale-key ${place}`}>
            {name}
          </span>
        ))}
      </div>
      <figcaption>{text}</figcaption>
    </figure>
  );
}
