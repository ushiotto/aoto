import type { MarkerHand } from "../hooks/useMarkers";
import { dragReading } from "../logic/markerDrag";
import { beatText } from "../logic/laneDrawing";
import { beatEdit } from "../logic/warpCommands";
import { markerReading, type MarkerRow } from "../logic/warpMarkers";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  row: MarkerRow;
  hand: MarkerHand;
}

/** マーカーの帯の読みと、選んだマーカーの拍、足す・消すボタン。 */
export function MarkerTools({ row, hand }: Props) {
  const { picked, drag, typing, add, remove } = hand;
  const reading = drag === null ? markerReading(row, picked) : dragReading(drag);
  const least = row.markers.length <= 2;
  return (
    <>
      <output className="fit" title={reading}>
        {reading}
      </output>
      {picked !== null &&
        (typing.open ? (
          <EditInput
            className="marker-beat"
            label="選んだマーカーの新しい拍"
            text={beatEdit(picked.marker.beat)}
            onCancel={typing.cancel}
            onLeave={typing.leave}
            onCommit={typing.commit}
          />
        ) : (
          <OpButton
            operation="warp_marker_beat"
            className="marker-beat"
            aria-label="選んだマーカーの拍を打ち込む"
            title="音のこの場所が、何拍めに来るか — 押すと打ち込める"
            onClick={typing.begin}
          >
            {beatText(picked.marker.beat)}
          </OpButton>
        ))}
      <OpButton
        operation="warp_marker_add"
        disabled={add === null}
        title={
          add === null
            ? "次のマーカーとのあいだに、足す隙間がない"
            : "選んだマーカー (なければ、最初の) と次のあいだに足す。足しただけでは、音は変わらない"
        }
        onClick={() => {
          add?.();
        }}
      >
        ＋ マーカー
      </OpButton>
      {picked !== null && (
        <OpButton
          operation="warp_marker_delete"
          disabled={least}
          title={least ? "マーカーは、2 つより少なくできない" : "選んだマーカーを消す"}
          onClick={remove}
        >
          × マーカー
        </OpButton>
      )}
    </>
  );
}
