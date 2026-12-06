//! The panel's copy keys, and the one place a language picks a catalog.

use super::Lang;

macro_rules! messages {
    ($($name:ident),+ $(,)?) => {
        /// One piece of product copy; every catalog answers every variant.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Msg {
            $($name),+
        }

        impl Msg {
            /// Every variant, for the tests that must cover all of them.
            #[cfg(test)]
            pub(crate) const ALL: &[Self] = &[$(Self::$name),+];
        }
    };
}

messages! {
    Brand,
    MenuTitle,
    WidgetsTitle,
    EnvTitle,
    CameraTitle,
    AttitudeTitle,
    AudioTitle,
    SpeakerTitle,
    TextTitle,
    PageMenu,
    PageInput,
    PageAttitude,
    PageAudio,
    PageSpeaker,
    PageCamera,
    PageNetwork,
    PageEnv,
    PageText,
    PageWidgets,
    HoldBoot,
    Setup,
    NoCam,
    Wait,
    Retrying,
    NoIn,
    Clip,
    TapRetry,
    TapToRec,
    Mute,
    NoOut,
    TapPlay,
    HoldMute,
    Idle,
    Recording,
    Stopped,
    Playing,
    ReadFailed,
    NoSample,
    Filled,
    Outlined,
    Bare,
    On,
    Off,
    Value,
    Choose,
    Row,
    Detail,
    SectionActions,
    SectionSelection,
    SectionInput,
    SectionDisplay,
    SectionRows,
    DisplayNames,
    LangEn,
    LangZh,
    LangHant,
    ThemeDark,
    ThemeLight,
    PageAdvanced,
    PageFeedback,
    PageExtended,
    PageData,
    PageList,
    PageScroll,
    PageLighting,
    SectionDevices,
    SectionUi,
    SectionGlow,
    SectionBacklight,
    ScopeOff,
    ScopePage,
    ScopeAll,
    PatternBreath,
    PatternSteady,
    PatternCycle,
    PatternAurora,
    PatternCandle,
    PatternPulse,
    PatternHeartbeat,
    PatternLightning,
    PatternSparkle,
    PatternStrobe,
    PatternPolice,
    PatternSos,
    HintOff,
    HintPage,
    HintAll,
    Period,
    Hue,
    Peak,
    Backlight,
    PeakNote,
    SteadyNote,
    CycleNote,
    AuroraNote,
    CandleNote,
    PulseNote,
    HeartbeatNote,
    LightningNote,
    SparkleNote,
    StrobeNote,
    PoliceNote,
    SosNote,
    AdvancedTitle,
    FeedbackTitle,
    ExtendedTitle,
    DataTitle,
    ListTitle,
    ScrollTitle,
    ScrollHint,
    SectionOverlay,
    Refresh,
    Loading,
    Ended,
    Failed,
    Empty,
    Clear,
    Delete,
    Ok,
    Cancel,
    Search,
    Name,
    Mail,
    Save,
    Saved,
    Busy,
    Dialog,
    CapTable,
    CapChart,
    CapGauge,
    CapSwipe,
    CapEmpty,
    CapDialog,
    CapMenu,
    CapSheet,
    CapAppBar,
    CapNav,
    CapTabs,
    CapPager,
    CapAccordion,
    CapSegmented,
    CapStepper,
    CapBanner,
    CapToast,
    CapSkeleton,
    CapOverlay,
    CapMarquee,
    MarqueeSample,
    CapSparkline,
    CapCard,
    CapSearch,
    CapChips,
    CapForm,
    CapNumber,
    CapKeypad,
    Confirm,
    DialogBody,
    SortBy,
    Details,
    BodyCopy,
    CardDetail,
    Toast,
    Key,
    Tooltip,
    PlannerTitle,
    RecordsTitle,
    PagePlanner,
    PageRecords,
    CapCalendar,
    CapTimePicker,
    CapDatetime,
    Date,
    Time,
    PickerDate,
    PickerTime,
    CapRating,
    CapColorPicker,
    CapTree,
    CapTimeline,
    CapHeatmap,
    CapReorder,
    CapCarousel,
    Auto,
    PrevMonth,
    NextMonth,
    Less,
    More,
    Copy,
    Cut,
    Paste,
    SelectAll,
    ControlScan,
    ControlLeave,
    ControlForget,
    ControlKeep,
    ControlAccessPoint,
    ControlPanel,
    ControlPass,
    ControlNoPass,
    LeaveBody,
    ForgetBody,
    AssociatingBody,
    AssociatedBody,
    SetupMode,
    SetupStarting,
    SetupOpen,
    SetupApPrefix,
    SetupPassPrefix,
    Joining,
    Joined,
    NotScanned,
    NoNetworks,
}

impl Msg {
    pub const fn text(self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => super::en::text(self),
            Lang::ZhHans => super::zh_hans::text(self),
            Lang::ZhHant => super::zh_hant::text(self),
        }
    }

    pub const fn bytes(self, lang: Lang) -> &'static [u8] {
        self.text(lang).as_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::font::Face;

    #[test]
    fn every_message_answers_every_language() {
        for msg in Msg::ALL {
            for lang in Lang::ALL {
                let text = msg.text(*lang);
                assert!(!text.is_empty(), "{msg:?} in {lang:?}");
                let face = Face::new();
                for ch in text.chars() {
                    assert!(face.has(ch), "{msg:?} in {lang:?} lacks {ch:?}");
                }
            }
        }
    }
}
