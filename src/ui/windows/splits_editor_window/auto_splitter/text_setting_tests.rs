//! Owns the existing text-override serialization regression without controls or a
//! runtime. Empty and whitespace values are intentional fixture data; the authored
//! test name, loop and assertions stay at the same qualified module path.

use crate::ui::windows::splits_editor_window::auto_splitter::values::explicit_auto_splitter_text_setting_change;
use livesplit_core::{
    StoredAutoSplitterSettings,
    auto_splitting::settings::{Map as AutoSplitterSettingsMap, Value as AutoSplitterSettingValue},
};

#[test]
fn empty_and_whitespace_text_overrides_survive_serialization() {
    assert!(
        explicit_auto_splitter_text_setting_change(None, "default", "default".into()).is_none()
    );

    for text in ["", "  route / with spaces  "] {
        let value =
            explicit_auto_splitter_text_setting_change(None, "default", text.into()).unwrap();
        let mut map = AutoSplitterSettingsMap::new();
        map.insert("text".into(), value);
        let mut stored = StoredAutoSplitterSettings::new();
        stored.set_settings_map(map);
        let parsed = StoredAutoSplitterSettings::parse(&stored.to_xml_string()).unwrap();
        let saved = parsed.settings_map();

        assert_eq!(
            saved
                .get("text")
                .and_then(AutoSplitterSettingValue::as_string)
                .map(AsRef::as_ref),
            Some(text)
        );

        assert!(
            explicit_auto_splitter_text_setting_change(
                saved.get("text"),
                "new default",
                text.into()
            )
            .is_none()
        );
    }
}
