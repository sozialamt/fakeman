//! The app's asset source: gpui-kit's icons plus fakeman's own files, such
//! as the flags shown next to each data language.

use std::borrow::Cow;

use fakeman_core::Locale;
use gpui_kit::assets::AllAssets;
use gpui_kit::{AssetSource, Result, SharedString};

/// Flag images keyed by locale code. The SVGs are 3:2 and twice the size
/// they are drawn at, because GPUI rasterises SVG images at their own size.
const FLAGS: [(&str, &[u8]); 14] = [
    ("en", include_bytes!("../assets/flags/en.svg")),
    ("ar_SA", include_bytes!("../assets/flags/ar_SA.svg")),
    ("cy_GB", include_bytes!("../assets/flags/cy_GB.svg")),
    ("de_DE", include_bytes!("../assets/flags/de_DE.svg")),
    ("fa_IR", include_bytes!("../assets/flags/fa_IR.svg")),
    ("fr_FR", include_bytes!("../assets/flags/fr_FR.svg")),
    ("it_IT", include_bytes!("../assets/flags/it_IT.svg")),
    ("ja_JP", include_bytes!("../assets/flags/ja_JP.svg")),
    ("nl_NL", include_bytes!("../assets/flags/nl_NL.svg")),
    ("pt_BR", include_bytes!("../assets/flags/pt_BR.svg")),
    ("pt_PT", include_bytes!("../assets/flags/pt_PT.svg")),
    ("tr_TR", include_bytes!("../assets/flags/tr_TR.svg")),
    ("zh_CN", include_bytes!("../assets/flags/zh_CN.svg")),
    ("zh_TW", include_bytes!("../assets/flags/zh_TW.svg")),
];

const FLAG_DIR: &str = "flags/";

/// The asset path of a locale's flag, for `img()`.
pub fn flag_path(locale: Locale) -> SharedString {
    format!("{FLAG_DIR}{}.svg", locale.code()).into()
}

fn flag(path: &str) -> Option<&'static [u8]> {
    let code = path.strip_prefix(FLAG_DIR)?.strip_suffix(".svg")?;
    FLAGS
        .iter()
        .find(|(flag, _)| *flag == code)
        .map(|(_, bytes)| *bytes)
}

pub struct FakemanAssets;

impl AssetSource for FakemanAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match flag(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = AllAssets.list(path)?;
        paths.extend(
            FLAGS
                .iter()
                .map(|(code, _)| SharedString::from(format!("{FLAG_DIR}{code}.svg")))
                .filter(|flag| flag.starts_with(path)),
        );
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use fakeman_core::Locale;
    use gpui_kit::AssetSource as _;

    use super::{FLAGS, FakemanAssets, flag_path};

    #[test]
    fn every_locale_has_a_flag() {
        assert_eq!(FLAGS.len(), Locale::ALL.len());
        for locale in Locale::ALL {
            let bytes = FakemanAssets
                .load(&flag_path(locale))
                .unwrap()
                .unwrap_or_else(|| panic!("no flag for {}", locale.code()));
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
        }
    }

    #[test]
    fn other_paths_come_from_gpui_kit() {
        assert!(FakemanAssets.load("icons/send.svg").unwrap().is_some());
        assert!(FakemanAssets.load("flags/xx_XX.svg").is_err());
        let flags = FakemanAssets.list("flags/").unwrap();
        assert!(flags.iter().any(|path| path == "flags/de_DE.svg"));
    }
}
