//! キーとパッドの割り当ての編集。

use crate::command::family::Mappings;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::mapping::{check_mapping_count, MapRange, Mapping};
use crate::project::Project;

impl Project {
    pub(super) fn plan_mappings(
        &self,
        command: Mappings<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Mappings::MappingAdd { source, target } => {
                check_mapping_count(self.mappings.len() + 1)?;
                let target = self.map_target(*target)?;
                let value = Mapping {
                    id: ids.allocate()?,
                    source: source.clone(),
                    target,
                    range: target.full_range(),
                };
                self.check_mapping(&value)?;
                Ok(vec![Change::MappingAdded {
                    mapping: self.mappings.len() + 1,
                    value: Box::new(value),
                }])
            }
            Mappings::MappingSetSource { mapping, source } => self.remap(*mapping, |mapping| {
                mapping.source.clone_from(source);
            }),
            Mappings::MappingSetRange { mapping, from, to } => {
                // -0.0 は 0.0 にする (`crate::ParamDescriptor::canonical` と同じ理由)。
                let clean = |value: f32| if value == 0.0 { 0.0 } else { value };
                let range = MapRange {
                    from: clean(*from),
                    to: clean(*to),
                };
                self.remap(*mapping, |mapping| mapping.range = Some(range))
            }
            Mappings::MappingRemove { mapping } => {
                let (index, value) = self.mapping_position(*mapping)?;
                Ok(vec![Change::MappingRemoved {
                    mapping: index + 1,
                    value: Box::new(value.clone()),
                }])
            }
        }
    }
}
