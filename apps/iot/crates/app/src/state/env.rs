//! Build-time product configuration: the page the firmware comes up on, the demand it starts
//! with, and whether this build is a panel bench.
//!
//! They come from `option_env!` and are resolved by `const fn`, so the run-time path never
//! turns them into a string — `@/development/iot/flashing.md` has the measurement behind that.
//! The bench flag lives here rather than in `bench` so the network worker never names the
//! harness that suppresses its build credential.

use crate::shared::i18n::Lang;
use crate::state::PageId;
use iot_core::demand::{Override, parse_override};
use iot_core::ui::ThemeId;

pub(crate) fn lang() -> Lang {
    if let Some(name) = UNKNOWN_LANG {
        log::warn!("[IOT] IOT_LANG={name:?} is not a language, printing English");
    }
    LANG
}

pub(crate) fn theme() -> ThemeId {
    if let Some(name) = UNKNOWN_THEME {
        log::warn!("[IOT] IOT_THEME={name:?} is not a theme, drawing dark");
    }
    THEME
}

pub(crate) fn boot_page() -> PageId {
    if let Some(name) = UNKNOWN_BOOT_PAGE {
        log::warn!("[IOT] IOT_BOOT_PAGE={name:?} is not a page, booting on Input");
    }
    BOOT_PAGE
}

pub(crate) fn boot_override() -> Override {
    let parsed = parse_override(option_env!("IOT_DEMAND").unwrap_or(""));
    if option_env!("IOT_DEMAND").is_some() && !parsed.names_anything() {
        log::warn!("[IOT] IOT_DEMAND named nothing this firmware recognises: ignored");
    }
    parsed
}

/// The network this build was named, if it was named one. Probes join it regardless of the
/// panel; the product's own path decides separately (`network::link`).
pub fn build_wifi_credentials() -> Option<(&'static str, &'static str)> {
    let ssid = option_env!("IOT_WIFI_SSID")?;
    let password = option_env!("IOT_WIFI_PSK")?;
    Some((ssid, password))
}

/// What a request fetches when the build names nothing: the dev machine's own page.
#[cfg(any(feature = "localpage", test))]
pub(crate) const DEFAULT_HTTP_URL: &str = "http://127.0.0.1:3000/";

/// The URL a test starts from. Plain HTTP only: the client speaks no TLS this generation, so a
/// build that names anything else has no request to make.
#[cfg(any(feature = "localpage", test))]
pub(crate) fn http_url() -> Option<&'static str> {
    let url = http_url_from_env(option_env!("IOT_HTTP_URL"));
    if option_env!("IOT_HTTP_URL").is_some() && url.is_none() {
        log::warn!("[IOT] IOT_HTTP_URL is not a plain http:// URL; requests report a bad URL");
    }
    url
}

#[cfg(any(feature = "localpage", test))]
const fn http_url_from_env(url: Option<&str>) -> Option<&str> {
    match url {
        Some(url) => plain_http(url),
        None => Some(DEFAULT_HTTP_URL),
    }
}

#[cfg(any(feature = "localpage", test))]
const fn plain_http(url: &str) -> Option<&str> {
    let url = url.trim_ascii();
    let bytes = url.as_bytes();
    let scheme = b"http://";
    if bytes.len() <= scheme.len() {
        return None;
    }
    let mut index = 0;
    while index < scheme.len() {
        if !bytes[index].eq_ignore_ascii_case(&scheme[index]) {
            return None;
        }
        index += 1;
    }
    Some(url)
}

/// Whether this build replays a credential through the panel rather than being handed one.
/// Only the credential choice below asks, so the flag exists only where the radio does.
#[cfg(feature = "wifi")]
const BENCH: bool = option_env!("IOT_PANEL_BENCH").is_some();

/// The network this build was named, unless the build is a bench run: a bench image has to join
/// whatever the panel names, not the credential its build happens to carry.
#[cfg(feature = "wifi")]
pub(crate) fn build_credentials() -> Option<(&'static str, &'static str)> {
    if BENCH {
        return None;
    }
    build_wifi_credentials()
}

const BOOT_PAGE: PageId = boot_page_from_env(option_env!("IOT_BOOT_PAGE"));

const LANG: Lang = lang_from_env(option_env!("IOT_LANG"));

const UNKNOWN_LANG: Option<&str> = unknown_lang(option_env!("IOT_LANG"));

const THEME: ThemeId = theme_from_env(option_env!("IOT_THEME"));

const UNKNOWN_THEME: Option<&str> = unknown_theme(option_env!("IOT_THEME"));

const fn lang_from_env(name: Option<&str>) -> Lang {
    let Some(name) = name else {
        return Lang::En;
    };
    match Lang::from_name(name) {
        Some(lang) => lang,
        None => Lang::En,
    }
}

const fn unknown_lang(name: Option<&str>) -> Option<&str> {
    let Some(name) = name else {
        return None;
    };
    let trimmed = name.trim_ascii();
    if trimmed.is_empty() || Lang::from_name(trimmed).is_some() {
        return None;
    }
    Some(name)
}

const fn theme_from_env(name: Option<&str>) -> ThemeId {
    match name {
        Some(name) => match theme_name(name) {
            Some(theme) => theme,
            None => ThemeId::Dark,
        },
        None => ThemeId::Dark,
    }
}

const fn theme_name(name: &str) -> Option<ThemeId> {
    let name = name.trim_ascii().as_bytes();
    if eq_ignore_ascii_case(name, b"light") {
        Some(ThemeId::Light)
    } else if eq_ignore_ascii_case(name, b"dark") {
        Some(ThemeId::Dark)
    } else {
        None
    }
}

const fn unknown_theme(name: Option<&str>) -> Option<&str> {
    let Some(name) = name else {
        return None;
    };
    let trimmed = name.trim_ascii();
    if trimmed.is_empty() || theme_name(trimmed).is_some() {
        return None;
    }
    Some(name)
}

const fn eq_ignore_ascii_case(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if !left[index].eq_ignore_ascii_case(&right[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const UNKNOWN_BOOT_PAGE: Option<&str> = unknown_page(option_env!("IOT_BOOT_PAGE"));

const fn boot_page_from_env(name: Option<&str>) -> PageId {
    let Some(name) = name else {
        return PageId::Menu;
    };
    match bootable_page(name) {
        Some(page) => page,
        None => PageId::Input,
    }
}

/// `Splash` is a page and has a name, but it is the transient the boot lands *through*, never
/// on, so its manifest row is not bootable.
const fn bootable_page(name: &str) -> Option<PageId> {
    match PageId::from_path(name) {
        Some(page) if page.bootable() => Some(page),
        _ => None,
    }
}

const fn unknown_page(name: Option<&str>) -> Option<&str> {
    let Some(name) = name else {
        return None;
    };
    let trimmed = name.trim_ascii();
    if trimmed.is_empty() || bootable_page(trimmed).is_some() {
        return None;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::{
        boot_page_from_env, http_url_from_env, lang_from_env, theme_from_env, unknown_lang,
        unknown_page, unknown_theme,
    };
    use crate::shared::i18n::Lang;
    use crate::shared::route::SPLASH_MS;
    use crate::state::PageId;
    use iot_core::ui::ThemeId;

    #[test]
    fn every_bootable_page_answers_to_its_name() {
        for page in PageId::ALL {
            if !page.bootable() {
                continue;
            }
            assert_eq!(boot_page_from_env(Some(page.path())), page, "{page:?}");
        }
    }

    #[test]
    fn a_name_survives_case_and_stray_whitespace() {
        for name in ["CAMERA", "Camera", "  camera  ", "\tcamera\n"] {
            assert_eq!(
                boot_page_from_env(Some(name)),
                PageId::Camera,
                "{name:?} should resolve"
            );
        }
    }

    #[test]
    fn an_unnamed_build_comes_up_on_the_menu() {
        assert_eq!(boot_page_from_env(None), PageId::Menu, "unset");
    }

    #[test]
    fn anything_unusable_lands_on_input() {
        assert_eq!(boot_page_from_env(Some("")), PageId::Input, "empty");
        assert_eq!(boot_page_from_env(Some("   ")), PageId::Input, "blank");
        assert_eq!(
            boot_page_from_env(Some("photograph")),
            PageId::Input,
            "a name that is not a page"
        );
    }

    #[test]
    fn only_a_name_no_page_answers_to_is_reported() {
        for name in ["INPUT", "  attitude  ", "\tnetwork\n"] {
            assert_eq!(unknown_page(Some(name)), None, "{name:?}");
        }
        assert_eq!(unknown_page(None), None, "unset");
        assert_eq!(unknown_page(Some("   ")), None, "blank");
        assert_eq!(
            unknown_page(Some("photograph")),
            Some("photograph"),
            "an unknown name"
        );
    }

    #[test]
    fn the_splash_is_not_a_boot_page() {
        assert!(!PageId::Splash.bootable());
        assert_eq!(PageId::Splash.timeout_ms(), Some(SPLASH_MS));
        assert_eq!(boot_page_from_env(Some("splash")), PageId::Input);
        assert_eq!(unknown_page(Some("splash")), Some("splash"));
    }

    #[test]
    fn a_theme_name_survives_case_and_space() {
        assert_eq!(theme_from_env(None), ThemeId::Dark, "unset draws dark");
        assert_eq!(theme_from_env(Some(" light ")), ThemeId::Light);
        assert_eq!(theme_from_env(Some("DARK")), ThemeId::Dark);
        assert_eq!(
            theme_from_env(Some("sepia")),
            ThemeId::Dark,
            "an unknown name draws dark"
        );
        assert_eq!(unknown_theme(Some("sepia")), Some("sepia"));
        assert_eq!(unknown_theme(Some("  ")), None);
        assert_eq!(unknown_theme(Some("light")), None);
    }

    #[test]
    fn an_unnamed_build_fetches_the_dev_machine() {
        assert_eq!(http_url_from_env(None), Some("http://127.0.0.1:3000/"));
    }

    #[test]
    fn only_a_plain_http_url_survives() {
        assert_eq!(
            http_url_from_env(Some(" http://example.com/x ")),
            Some("http://example.com/x"),
            "stray whitespace is not part of the URL"
        );
        assert_eq!(
            http_url_from_env(Some("HTTP://example.com/")),
            Some("HTTP://example.com/"),
            "the scheme is matched without case"
        );
        for name in ["https://example.com/", "example.com/", "http://", "  "] {
            assert_eq!(http_url_from_env(Some(name)), None, "{name:?}");
        }
    }

    #[test]
    fn a_language_name_survives_case_and_space() {
        assert_eq!(lang_from_env(None), Lang::En, "unset prints English");
        assert_eq!(lang_from_env(Some(" zh ")), Lang::ZhHans);
        assert_eq!(lang_from_env(Some("EN-us")), Lang::En);
        for name in ["zh-hant", "ZH_TW", "zh-hk", "zh-mo", "zh_hant"] {
            assert_eq!(lang_from_env(Some(name)), Lang::ZhHant, "{name:?}");
        }
        assert_eq!(
            lang_from_env(Some("fr")),
            Lang::En,
            "unknown prints English"
        );
        assert_eq!(unknown_lang(Some("fr")), Some("fr"));
        assert_eq!(unknown_lang(Some("  ")), None);
        assert_eq!(unknown_lang(Some("zh")), None);
    }
}
