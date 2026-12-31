//! コマンドの、CLI での書き方。組ごとに 1 つのファイル。

use aoto_core::Family;

use super::*;

mod assets;
mod clips;
mod devices;
mod envelopes;
mod launching;
mod lfos;
mod macros;
mod mappings;
mod mixing;
mod notes;
mod pads;
mod playing;
mod racks;
mod scenes;
mod song;
mod timeline;
mod tracks;
mod warping;

/// サブコマンドの名前と、順に書く引数。
type Line = (&'static str, Vec<String>);

/// 省ける引数のうち、名前で渡すもの (`--length=4`)。
pub(crate) fn command_flags(command: &Command) -> Vec<String> {
    let flag = |name: &str, value: Option<String>| value.map(|value| format!("--{name}={value}"));
    if let Command::PadAdd { low, high, .. } | Command::PadSetKeys { low, high, .. } = command {
        let name = match command {
            Command::PadAdd { name, .. } => name.clone(),
            _ => None,
        };
        let strengths = [("low", low), ("high", high)];
        let strengths = strengths.map(|(end, own)| flag(end, own.as_ref().map(s)));
        let all = strengths.into_iter().chain([flag("name", name)]);
        return all.flatten().collect();
    }
    let flags = match command {
        Command::DeviceInsert { chain, .. } | Command::DeviceMove { chain, .. } => {
            [flag("chain", chain.as_ref().map(s)), None]
        }
        Command::ArrangeAdd { length, .. } => [flag("length", length.as_ref().map(s)), None],
        Command::ArrangeMove { to_track, .. } => [flag("to-track", to_track.as_ref().map(s)), None],
        Command::ArrangeFade {
            fade_in, fade_out, ..
        } => [
            flag("fade-in", fade_in.as_ref().map(s)),
            flag("fade-out", fade_out.as_ref().map(s)),
        ],
        Command::ArrangeDuplicate { at, .. } => [flag("at", at.as_ref().map(s)), None],
        Command::ArrangeReturn { now, .. } => [now.then(|| "--now".to_owned()), None],
        Command::ArrangeScene { length, rests, .. } => [
            flag("length", length.as_ref().map(s)),
            rests.then(|| "--rests".to_owned()),
        ],
        Command::NotesMove { beats, pitch, .. } | Command::NotesCopy { beats, pitch, .. } => {
            [flag("beats", Some(s(beats))), flag("pitch", Some(s(pitch)))]
        }
        Command::PlacementsMove { beats, tracks, .. }
        | Command::PlacementsCopy { beats, tracks, .. } => [
            flag("beats", Some(s(beats))),
            flag("tracks", Some(s(tracks))),
        ],
        Command::MacroMap { from, to, .. } => [
            flag("from", from.as_ref().map(s)),
            flag("to", to.as_ref().map(s)),
        ],
        Command::NotesQuantize { amount, ends, .. } => [
            flag("amount", Some(s(amount))),
            ends.then(|| "--ends".to_owned()),
        ],
        _ => [None, None],
    };
    flags.into_iter().flatten().collect()
}

/// コマンドを、サブコマンドと引数にする。引数の順は `crates/aoto-core/src/command.rs` の項目の順。
pub(crate) fn command_arguments(command: &Command) -> Vec<String> {
    let (name, values) = match command.family() {
        Family::Tracks(own) => tracks::tracks(own),
        Family::Devices(own) => devices::devices(own),
        Family::Mixing(own) => mixing::mixing(own),
        Family::TrackStops(own) => playing::track_stops(own),
        Family::TrackSamples(own) => mixing::track_samples(own),
        Family::Pads(own) => pads::pads(own),
        Family::SceneAdds(own) => scenes::scene_adds(own),
        Family::SceneLaunches(own) => playing::scene_launches(own),
        Family::ClipContents(own) => clips::clip_contents(own),
        Family::Warping(own) => warping::warping(own),
        Family::Scenes(own) => scenes::scenes(own),
        Family::ClipPlaces(own) => clips::clip_places(own),
        Family::Envelopes(own) => envelopes::envelopes(own),
        Family::EnvelopeHands(own) => playing::envelope_hands(own),
        Family::Notes(own) => notes::notes(own),
        Family::SeveralNotes(own) => notes::several_notes(own),
        Family::ClipLaunches(own) => playing::clip_launches(own),
        Family::Launching(own) => launching::launching(own),
        Family::FollowSeeds(own) => playing::follow_seeds(own),
        Family::Assets(own) => assets::assets(own),
        Family::Timeline(own) => timeline::timeline(own),
        Family::Transport(own) => playing::transport(own),
        Family::SeveralPlacements(own) => song::several_placements(own),
        Family::Song(own) => song::song(own),
        Family::ArrangeReturns(own) => playing::arrange_returns(own),
        Family::Racks(own) => racks::racks(own),
        Family::Macros(own) => macros::macros(own),
        Family::Lfos(own) => lfos::lfos(own),
        Family::Mappings(own) => mappings::mappings(own),
        Family::History(own) => playing::history(own),
    };
    // `-` で始まる引数 (負の数) がオプションと読まれないよう、その前に `--` を置く (画面の下に出る行と同じ)。
    let separator = values.iter().any(|value| value.starts_with('-'));
    std::iter::once(name.to_owned())
        .chain(command_flags(command))
        .chain(separator.then(|| "--".to_owned()))
        .chain(values)
        .collect()
}
