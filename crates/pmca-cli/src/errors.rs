//! Turning errors into text in the user's language.

use crate::*;

/// Renders an error in the user's language where a translation exists.
///
/// An unknown key makes [`Localizer::tr`] echo the key back, which would put
/// `err-usb-stall` on screen; that case falls back to the English `Display`
/// text, as does any error that carries no structured code at all (file and
/// argument handling).
pub(crate) fn error_text(error: &(dyn std::error::Error + 'static), l: &Localizer) -> String {
    let Some((code, detail)) = structured_error(error) else {
        return error.to_string();
    };
    let key = format!("err-{code}");
    let translated = l.tr(&key);
    if translated == key {
        return error.to_string();
    }
    let translated = with_platform_hint(code, translated, l);
    match detail {
        Some(detail) => format!("{translated} ({detail})"),
        None => translated,
    }
}

/// A failed USB transfer on macOS has a cause the generic advice does not
/// cover: macOS withholds mass-storage access from a program launched through
/// an administrator prompt unless the launching app may use removable volumes.
/// The same program run with `sudo` in Terminal gets through. The error code
/// alone does not prove that cause, so the text is phrased as something to try.
fn with_platform_hint(code: &str, text: String, l: &Localizer) -> String {
    if code == "usb-transfer" && cfg!(target_os = "macos") {
        format!("{text} {}", l.tr("usb-transfer-macos-hint"))
    } else {
        text
    }
}

/// The stable code and variable detail of an error that carries them.
///
/// Commands reach the camera on two routes: the orchestrated ones go through
/// `pmca-app`, the console-only updater-shell REPL calls `pmca-usb` directly
/// and boxes those errors as they are.
/// The three types carry the same pair but are unrelated, so each has to be
/// tried in turn — recognizing only `pmca_app::Error` left the direct route
/// printing English next to a translated prefix.
pub(crate) fn structured_error(
    error: &(dyn std::error::Error + 'static),
) -> Option<(&'static str, Option<String>)> {
    if let Some(e) = error.downcast_ref::<pmca_app::Error>() {
        return Some((e.code(), e.detail()));
    }
    if let Some(e) = error.downcast_ref::<pmca_usb::Error>() {
        return Some((e.code(), e.detail()));
    }
    if let Some(e) = error.downcast_ref::<pmca_market::Error>() {
        return Some((e.code(), e.detail()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_macos_transfer_hint_is_added_on_macos_only() {
        let l = Localizer::new("en-US");
        let error: Box<dyn std::error::Error> = pmca_usb::Error::Transfer("x".into()).into();
        let text = error_text(error.as_ref(), &l);
        assert!(text.starts_with(&l.tr("err-usb-transfer")));
        assert_eq!(text.contains(&l.tr("usb-transfer-macos-hint")), cfg!(target_os = "macos"));
        let other: Box<dyn std::error::Error> = pmca_usb::Error::NoDevice.into();
        assert!(!error_text(other.as_ref(), &l).contains(&l.tr("usb-transfer-macos-hint")));
    }
}
