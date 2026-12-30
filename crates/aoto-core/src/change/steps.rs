//! 変更の並びを、1 段として当てる。

use crate::change::find::broken;
use crate::change::places::Places;
use crate::change::{Change, Direction};
use crate::command::CommandError;
use crate::ids::{Host, TrackId};
use crate::pads::check_pad_chains;
use crate::project::Project;
use crate::racks::check_racks;
use std::collections::BTreeSet;

/// 1 つの段の中で、デバイスの並び・鍵・ラックの表のどれかが変わった持ち主 (`None` はマスター)。
///
/// 並びと表を別々に変える段は、途中で食い違うので、段の終わりに 1 度だけ見る。変わった持ち主だけを見る: 履歴には何万段もありうる。
#[derive(Debug, Default)]
pub(crate) struct Reshaped(BTreeSet<Option<TrackId>>);

impl Reshaped {
    /// `project` に当て終えた `change` で、変わった持ち主。トラックごと現れるときは、そこで見てある ([`insert_track`])。
    pub(crate) fn note(&mut self, change: &Change, project: &Project) {
        let host = match change {
            Change::DeviceAdded { track, .. }
            | Change::DeviceRemoved { track, .. }
            | Change::DeviceMoved { track, .. } => match track.track() {
                None => None,
                Some(track) => {
                    let found = track.checked_sub(1).and_then(|at| project.tracks.get(at));
                    let Some(found) = found else { return };
                    Some(found.id)
                }
            },
            Change::Key { track_id, .. } | Change::Racks { track_id, .. } => track_id.track(),
            Change::Pad { track_id, .. } => Some(*track_id),
            _ => return,
        };
        self.0.insert(host);
    }

    /// 変わった持ち主の並びと表が、合っているか ([`check_racks`])。段の中で消えたトラックは、見ない。
    pub(crate) fn check(&self, project: &Project) -> Result<(), CommandError> {
        for host in &self.0 {
            let (host, devices, racks) = match host {
                None => (Host::Master, &project.master.devices, &project.master.racks),
                Some(id) => match project.tracks.iter().find(|own| own.id == *id) {
                    Some(own) => {
                        check_pad_chains(&own.racks, &own.pads)
                            .map_err(|error| broken(error.to_string()))?;
                        (Host::Track(*id), &own.devices, &own.racks)
                    }
                    None => continue,
                },
            };
            check_racks(devices, racks)
                .map_err(|error| broken(format!("{}: {error}", host.named())))?;
        }
        Ok(())
    }
}

/// `changes` (1 つの段) を順に適用する (`Back` なら、逆順に逆向きで)。途中で失敗したら、適用したぶんを戻す。
///
/// # Errors
///
/// [`Change::apply`] が失敗したとき、当て終えた姿で、デバイスの並びとラックの表が合わないとき ([`Reshaped`])。その場合、`project` は変わらない。
pub(crate) fn apply_all(
    changes: &[Change],
    project: &mut Project,
    direction: Direction,
) -> Result<(), CommandError> {
    let opposite = match direction {
        Direction::Forward => Direction::Back,
        Direction::Back => Direction::Forward,
    };
    let order: Vec<&Change> = match direction {
        Direction::Forward => changes.iter().collect(),
        Direction::Back => changes.iter().rev().collect(),
    };
    let mut places = Places::default();
    let mut reshaped = Reshaped::default();
    let mut done = 0;
    let mut applied = Ok(());
    for change in &order {
        applied = change.apply(project, &mut places, direction);
        if applied.is_err() {
            break;
        }
        reshaped.note(change, project);
        done += 1;
    }
    let applied = applied.and_then(|()| reshaped.check(project));
    if applied.is_err() {
        for change in order.iter().take(done).rev() {
            change.apply(project, &mut places, opposite)?;
        }
    }
    applied
}
