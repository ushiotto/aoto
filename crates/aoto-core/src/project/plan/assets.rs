//! テンポと、音声ファイルの編集。

use crate::assets::{asset_uses, check_still_a_table, check_unused, Asset};
use crate::change::Change;
use crate::command::family::Assets;
use crate::command::CommandError;
use crate::ids::IdAllocator;
use crate::project::{check_tempo, Project};

impl Project {
    pub(super) fn plan_assets(
        &self,
        command: Assets<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Assets::TempoSet { bpm } => {
                check_tempo(*bpm)?;
                Ok(vec![Change::Tempo {
                    before: self.tempo,
                    after: *bpm,
                }])
            }
            Assets::AssetAdd { source } => {
                self.check_room_for_asset()?;
                source.check()?;
                Ok(vec![Change::AssetAdded {
                    asset: self.assets.len() + 1,
                    value: Box::new(Asset {
                        id: ids.allocate()?,
                        source: (**source).clone(),
                    }),
                }])
            }
            Assets::AssetRemove { asset } => {
                let (index, value) = self.asset_position(*asset)?;
                check_unused(value.id, &asset_uses(self))?;
                Ok(vec![Change::AssetRemoved {
                    asset: index + 1,
                    value: Box::new(value.clone()),
                }])
            }
            Assets::AssetReplace { asset, source } => {
                let (_, found) = self.asset_position(*asset)?;
                source.check()?;
                check_still_a_table(self, found.id, source)?;
                Ok(vec![Change::AssetReplaced {
                    asset_id: found.id,
                    before: Box::new(found.source.clone()),
                    after: source.clone(),
                }])
            }
        }
    }
}
