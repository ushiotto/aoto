//! MIDI の割り当ての変更。

use crate::change::family::Mappings;
use crate::change::find::{broken, insertion, position};
use crate::change::Direction;
use crate::command::CommandError;
use crate::mapping::{check_mapping_count, Mapping};
use crate::project::Project;

#[cfg(doc)]
use crate::change::Change;

impl Mappings<'_> {
    /// [`Change::apply`]
    pub(super) fn apply(
        self,
        project: &mut Project,
        direction: Direction,
    ) -> Result<(), CommandError> {
        use Direction::{Back, Forward};
        match (self, direction) {
            (Self::MappingAdded { mapping, value }, Forward)
            | (Self::MappingRemoved { mapping, value }, Back) => {
                insert_mapping(project, *mapping, value)
            }
            (Self::MappingAdded { mapping, value }, Back)
            | (Self::MappingRemoved { mapping, value }, Forward) => {
                let (index, _) = mapping_at(project, *mapping, value)?;
                project.mappings.remove(index);
                Ok(())
            }
            (
                Self::MappingChanged {
                    mapping,
                    before,
                    after,
                },
                _,
            ) => {
                let (from, to) = direction.pick(before, after);
                if (from.id, from.target) != (to.id, to.target) {
                    return Err(broken(format!(
                        "MIDI mapping {mapping} would become another one"
                    )));
                }
                mapping_at(project, *mapping, from)?;
                project.check_mapping(to)?;
                mapping_at(project, *mapping, from)?.1.clone_from(to);
                Ok(())
            }
        }
    }

    /// [`Change::changes_nothing`]
    pub(super) fn changes_nothing(self) -> bool {
        match self {
            Self::MappingChanged { before, after, .. } => before == after,
            Self::MappingAdded { .. } | Self::MappingRemoved { .. } => false,
        }
    }

    /// [`Change::touched`]
    pub(super) fn touched(self) -> Option<u16> {
        match self {
            Self::MappingAdded { .. }
            | Self::MappingRemoved { .. }
            | Self::MappingChanged { .. } => None,
        }
    }

    /// [`Change::bytes`] のうち、ヒープのぶん。
    pub(super) fn heap_bytes(self) -> usize {
        match self {
            Self::MappingAdded { value, .. } | Self::MappingRemoved { value, .. } => {
                size_of::<Mapping>() + value.heap_bytes()
            }
            Self::MappingChanged { before, after, .. } => {
                2 * size_of::<Mapping>() + before.heap_bytes() + after.heap_bytes()
            }
        }
    }
}

fn insert_mapping(
    project: &mut Project,
    mapping: usize,
    value: &Mapping,
) -> Result<(), CommandError> {
    let index = insertion(mapping, project.mappings.len(), "MIDI mapping")?;
    check_mapping_count(project.mappings.len() + 1)?;
    project.check_mapping(value)?;
    project.mappings.insert(index, value.clone());
    Ok(())
}

/// 位置 `mapping` の割り当て。`value` (記録したもの) と違えば断る。
fn mapping_at<'a>(
    project: &'a mut Project,
    mapping: usize,
    value: &Mapping,
) -> Result<(usize, &'a mut Mapping), CommandError> {
    let index = position(mapping, project.mappings.len(), "MIDI mapping")?;
    let found = project.mappings.get_mut(index);
    found
        .filter(|found| **found == *value)
        .map(|found| (index, found))
        .ok_or_else(|| {
            broken(format!(
                "MIDI mapping {mapping} is not the one that was recorded"
            ))
        })
}
