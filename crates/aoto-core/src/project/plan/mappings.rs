//! キーとパッドの割り当ての編集。

use crate::command::family::Mappings;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::{IdAllocator, MappingRef};
use crate::mapping::{check_mapping_count, MapRange, Mapping};
use crate::project::find::position_of;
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

    /// 割り当てと、その位置 (0 始まり)。
    fn mapping_position(&self, mapping: MappingRef) -> Result<(usize, &Mapping), CommandError> {
        position_of(&self.mappings, mapping)
            .and_then(|index| Some((index, self.mappings.get(index)?)))
            .ok_or(CommandError::NoSuchMapping(mapping))
    }

    /// 割り当て 1 つを `set` で書き換える変更。
    fn remap(
        &self,
        mapping: MappingRef,
        set: impl FnOnce(&mut Mapping),
    ) -> Result<Vec<Change>, CommandError> {
        let (index, before) = self.mapping_position(mapping)?;
        let mut after = before.clone();
        set(&mut after);
        self.check_mapping(&after)?;
        Ok(vec![Change::MappingChanged {
            mapping: index + 1,
            before: Box::new(before.clone()),
            after: Box::new(after),
        }])
    }
}
