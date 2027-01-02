//! 音声ファイルへの参照の変更。

use crate::assets::{
    asset_uses, check_asset_count, check_still_a_table, check_unused, Asset, AssetSource,
};
use crate::change::family::Assets;
use crate::change::find::{broken, insertion, position};
use crate::change::Direction;
use crate::command::CommandError;
use crate::project::Project;

#[cfg(doc)]
use crate::change::Change;

impl Assets<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (Self::AssetAdded { asset, value }, Forward)
            | (Self::AssetRemoved { asset, value }, Back) => insert_asset(project, *asset, value),
            (Self::AssetAdded { asset, value }, Back)
            | (Self::AssetRemoved { asset, value }, Forward) => {
                remove_asset(project, *asset, value)
            }
            (
                Self::AssetReplaced {
                    asset_id,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                check_still_a_table(project, *asset_id, to)?;
                let mut assets = project.assets.iter_mut();
                let target = assets
                    .find(|asset| asset.id == *asset_id && asset.source == **from)
                    .ok_or_else(|| {
                        broken(format!("asset {asset_id} is not the one that was recorded"))
                    })?;
                to.check()?;
                target.source.clone_from(to);
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::AssetReplaced { before, after, .. } => before == after,
            Self::AssetAdded { .. } | Self::AssetRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::AssetAdded { .. } | Self::AssetRemoved { .. } | Self::AssetReplaced { .. } => {
                None
            }
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::AssetAdded { value, .. } | Self::AssetRemoved { value, .. } => {
                size_of::<Asset>() + value.source.name.len()
            }
            Self::AssetReplaced { before, after, .. } => {
                2 * size_of::<AssetSource>() + before.name.len() + after.name.len()
            }
        }
    }
}

fn insert_asset(project: &mut Project, asset: usize, value: &Asset) -> Result<(), CommandError> {
    let index = insertion(asset, project.assets.len(), "asset")?;
    check_asset_count(project.assets.len() + 1)?;
    value.source.check()?;
    project.assets.insert(index, value.clone());
    Ok(())
}

fn remove_asset(project: &mut Project, asset: usize, value: &Asset) -> Result<(), CommandError> {
    let index = position(asset, project.assets.len(), "asset")?;
    if project.assets.get(index) != Some(value) {
        return Err(broken(format!(
            "asset {asset} is not the one that was recorded"
        )));
    }
    check_unused(value.id, &asset_uses(project))?;
    project.assets.remove(index);
    Ok(())
}
