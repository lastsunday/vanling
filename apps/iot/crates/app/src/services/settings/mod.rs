//! The device's own record: the words and the palette the panel prints with. A page names
//! either; nothing else writes them.

#[cfg(test)]
mod tests;

use crate::shared::intent::{BusinessIntent, ClipboardIntent, SettingsIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsService;

impl Service for SettingsService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Settings(SettingsIntent::SetLang { lang }) => state.lang = *lang,
            BusinessIntent::Settings(SettingsIntent::SetTheme { theme }) => state.theme = *theme,
            BusinessIntent::Settings(SettingsIntent::SetClicks { pattern, window_ms }) => {
                return (
                    None,
                    Effects {
                        clicks: Some((*pattern, *window_ms)),
                        ..Effects::default()
                    },
                );
            }
            BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len }) => {
                state
                    .clipboard
                    .set(&bytes[..usize::from(*len).min(bytes.len())]);
            }
            _ => return (None, Effects::NONE),
        }
        (None, Effects::NONE)
    }
}
