//! The models a model-specific tweak is meant for.
//!
//! Where a setting is stored, and on which models and firmware versions, is
//! the settings catalogue's business ([`crate::catalog`]); a tweak is offered
//! wherever the catalogue has a place for its setting. A list here says
//! something else: whom a tweak is *for*, on bodies that all hold the setting.

/// Bodies sold without RAW that record RAW+JPEG when the file format setting
/// says so (issue #37). Bodies sold with RAW choose it in their own menu.
pub const RAW_JPEG: &[&str] =
    &["DSC-HX20", "DSC-HX400", "DSC-HX60", "DSC-QX10", "DSC-QX100", "DSC-WX220", "DSC-WX350"];
