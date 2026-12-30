//! マクロの編集。

use crate::command::family::Macros;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::macros::Macro;
use crate::project::Project;

impl Project {
    pub(super) fn plan_macros(
        &self,
        command: Macros<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Macros::MacroAdd { track, rack, name } => self.rechain(*track, *rack, |own| {
                own.macros.push(Macro {
                    id: ids.allocate()?,
                    name: name.clone().unwrap_or_default(),
                    value: 0.0,
                    targets: Vec::new(),
                });
                Ok(())
            }),
            Macros::MacroRemove { track, r#macro } => {
                let (rack, at) = self.macro_position(*track, *r#macro)?;
                self.rechain(*track, rack, |own| {
                    own.macros.remove(at);
                    Ok(())
                })
            }
            Macros::MacroRename {
                track,
                r#macro,
                name,
            } => self.reknob(*track, *r#macro, |own| {
                own.name.clone_from(name);
                Ok(())
            }),
            Macros::MacroMap {
                track,
                r#macro,
                device,
                param,
                from,
                to,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.map(found, *param, (*from, *to))?;
                    Ok(())
                })
            }
            Macros::MacroUnmap {
                track,
                r#macro,
                device,
                param,
            } => {
                let (_, _, found) = self.device_position(*track, *device)?;
                self.reknob(*track, *r#macro, |own| {
                    own.unmap(found.id, *param)?;
                    Ok(())
                })
            }
            Macros::MacroSet {
                track,
                r#macro,
                value,
            } => self.turn_macro(*track, *r#macro, *value),
        }
    }
}
