//! Non-Windows locale observation from the existing environment-variable policy.
//!
//! The caller owns caching and language fallback. This reads but never mutates
//! the environment, preserving priority, unusable-value skipping and normalization.

pub(crate) fn system_locale() -> Option<String> {
    use std::env;

    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| env::var(key).ok())
        .map(|locale| {
            locale
                .split(['.', '@'])
                .next()
                .unwrap_or(&locale)
                .replace('_', "-")
        })
}
