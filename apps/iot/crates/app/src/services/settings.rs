//! The device's own record: the words and the palette the panel prints with. A page names
//! either; nothing else writes them.

use crate::shared::intent::{BusinessIntent, SettingsIntent};
use crate::shared::model::{Command, DeviceState, Effects};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsService;

impl super::Service for SettingsService {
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
            _ => return (None, Effects::default()),
        }
        (None, Effects::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::Service;
    use crate::state::{Boot, DeviceManager};
    use iot_core::drivers::input::{ClickPattern, clicks};

    fn triple() -> BusinessIntent {
        BusinessIntent::Settings(SettingsIntent::SetClicks {
            pattern: ClickPattern::Triple,
            window_ms: 180,
        })
    }

    #[test]
    fn a_settings_intent_names_the_button_policy() {
        let mut state = DeviceState::default();
        let (_, effects) = SettingsService.apply(&triple(), &mut state);
        assert_eq!(effects.clicks, Some((ClickPattern::Triple, 180)));
    }

    #[test]
    fn the_manager_installs_the_button_policy() {
        let before = (clicks().pattern(), clicks().window_ms() as u16);
        let mut manager = DeviceManager::boot(Boot::default());
        manager.apply_business(triple());
        assert_eq!(clicks().pattern(), ClickPattern::Triple);
        assert_eq!(clicks().window_ms(), 180);
        clicks().set(before.0, before.1);
    }
}
