//! 編集コマンドを、変更の並び ([`Change`]) にする。コマンドの組ごとに、1 つのファイル。

#![deny(
    clippy::wildcard_enum_match_arm,
    clippy::match_wildcard_for_single_variants,
    reason = "Command に variant を足したら、その変更 (Undo で戻すための中身) を、組のファイルで選ぶ"
)]

mod assets;
mod chains;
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
mod racks;
mod scenes;
mod slots;
mod song;
mod timeline;
mod tracks;
mod warping;

use crate::command::{Command, CommandError, Family};
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::project::Project;

impl Project {
    /// 編集コマンドを、いまの状態に対する変更の並び ([`Change`]) にする。プロジェクトは変えない。
    /// 並びを順に適用すると、コマンドを実行したことになる。逆順に逆向きで適用すると、取り消したことになる。
    ///
    /// **`Command` に編集の variant を足したら、その組のファイルに腕を足して、取り消せるだけの中身を持つ変更を返す。**
    /// 「それ以外」の腕 (`_ =>`) は書けない (コンパイルが通らない) ので、変更を持たない編集は作れない。
    /// 新しく作るものの ID は `ids` から取る。`Undo` / `Redo` と再生のコマンドは [`crate::Session`] が処理し、ここへは来ない。
    pub(crate) fn plan(
        &self,
        command: &Command,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command.family() {
            Family::Tracks(own) => self.plan_tracks(own, ids),
            Family::Devices(own) => self.plan_devices(own, ids),
            Family::Mixing(own) => self.plan_mixing(own),
            Family::TrackSamples(own) => self.plan_track_samples(own),
            Family::Pads(own) => self.plan_pads(own, ids),
            Family::SceneAdds(own) => self.plan_scene_adds(own, ids),
            Family::ClipContents(own) => self.plan_clip_contents(own, ids),
            Family::Warping(own) => self.plan_warping(own),
            Family::Scenes(own) => self.plan_scenes(own, ids),
            Family::ClipPlaces(own) => self.plan_clip_places(own, ids),
            Family::Envelopes(own) => self.plan_envelopes(own),
            Family::Notes(own) => self.plan_notes(own, ids),
            Family::SeveralNotes(own) => self.plan_several_notes(own, ids),
            Family::Launching(own) => self.plan_launching(own),
            Family::Assets(own) => self.plan_assets(own, ids),
            Family::Timeline(own) => self.plan_timeline(own),
            Family::SeveralPlacements(own) => self.plan_several_placements(own, ids),
            Family::Song(own) => self.plan_song(own, ids),
            Family::Racks(own) => self.plan_racks(own, ids),
            Family::Macros(own) => self.plan_macros(own, ids),
            Family::Lfos(own) => self.plan_lfos(own, ids),
            Family::Mappings(own) => self.plan_mappings(own, ids),
            // 編集ではないコマンド。Session が、ここへは渡さずに処理する (`Command::route`)。
            Family::TrackStops(_)
            | Family::SceneLaunches(_)
            | Family::EnvelopeHands(_)
            | Family::ClipLaunches(_)
            | Family::FollowSeeds(_)
            | Family::Transport(_)
            | Family::ArrangeReturns(_)
            | Family::History(_) => Ok(Vec::new()),
        }
    }
}
