//! Owns native dialog assembly and runtime-file-filter conversion/description text.
//! Settings-value conversion and selection workflows stay outside this module.
//! Callers provide the current native path and runtime filters; authored descriptions
//! remain verbatim, while generated application descriptions use the existing locale.

use std::path::Path;

use livesplit_core::{Lang, auto_splitting::settings::FileFilter as AutoSplitterFileFilter};

use crate::{
    file_dialog,
    localization::{Label, current_or_auto_lang, resolve_current},
};

pub(super) fn file_dialog_for_auto_splitter_filters(
    filters: &[AutoSplitterFileFilter],
    current_path: Option<&Path>,
) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();

    for filter in filters {
        if let Some((description, extensions)) = auto_splitter_filter_extensions(filter) {
            let extension_refs = extensions.iter().map(String::as_str).collect::<Vec<_>>();
            if !extension_refs.is_empty() {
                dialog = dialog.add_filter(description, &extension_refs);
            }
        }
    }

    file_dialog::with_initial_path(
        dialog.add_filter(resolve_current(Label::AllFiles), &["*"]),
        current_path,
    )
}

pub(super) fn auto_splitter_file_dialog_with_initial_path(
    dialog: rfd::FileDialog,
    current_path: Option<&Path>,
) -> rfd::FileDialog {
    file_dialog::with_initial_path(dialog, current_path)
}

pub(super) fn auto_splitter_filter_extensions(
    filter: &AutoSplitterFileFilter,
) -> Option<(String, Vec<String>)> {
    match filter {
        AutoSplitterFileFilter::Name {
            description,
            pattern,
        } => {
            let extensions = pattern
                .split(' ')
                .filter_map(auto_splitter_filter_extension_from_pattern)
                .collect::<Vec<_>>();
            if extensions.is_empty() {
                return None;
            }

            Some((
                description.as_deref().map_or_else(
                    || auto_splitter_name_filter_description(pattern, current_or_auto_lang()),
                    ToString::to_string,
                ),
                extensions,
            ))
        }
        AutoSplitterFileFilter::MimeType(mime_type) => {
            let (top, sub) = mime_type.split_once('/')?;
            if top == "*" {
                return None;
            }

            let extensions = mime_guess::get_extensions(top, sub)?
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            if extensions.is_empty() {
                return None;
            }

            Some((
                auto_splitter_mime_description(top, sub, current_or_auto_lang()),
                extensions,
            ))
        }
    }
}

fn auto_splitter_filter_extension_from_pattern(pattern: &str) -> Option<String> {
    let (_, extension) = pattern.split_once('.')?;
    (extension != "*").then(|| extension.to_owned())
}

pub(super) fn auto_splitter_name_filter_description(pattern: &str, lang: Lang) -> String {
    let mime = pattern.split_whitespace().find_map(|pattern| {
        let (name, extension) = pattern.rsplit_once('.')?;
        if name != "*" || extension.contains('*') {
            return None;
        }
        mime_guess::from_ext(extension).first()
    });
    if let Some(mime) = mime {
        return auto_splitter_mime_description(
            mime.type_().as_str(),
            mime.subtype().as_str(),
            lang,
        );
    }

    let extensions = pattern
        .split_whitespace()
        .map(|pattern| {
            let (name, extension) = pattern.rsplit_once('.')?;
            (name == "*" && !extension.contains('*')).then(|| extension.to_uppercase())
        })
        .collect::<Option<Vec<_>>>();
    match extensions {
        Some(extensions) if !extensions.is_empty() => {
            // Translate the whole phrase, not an English suffix or conjunction:
            // languages differ in word order and how format names are joined.
            crate::localization::resolve(Label::FileTypePattern, Some(lang))
                .replace("{type}", &extensions.join(", "))
        }
        _ => pattern.trim().to_owned(),
    }
}

pub(super) fn auto_splitter_mime_description(top: &str, sub: &str, lang: Lang) -> String {
    let label = match top {
        "image" => Label::Image,
        "audio" => Label::AudioFiles,
        "video" => Label::VideoFiles,
        "text" => Label::TextFiles,
        "font" => Label::FontFiles,
        _ => Label::Files,
    };
    let category = crate::localization::resolve(label, Some(lang));
    if sub == "*" {
        category.to_owned()
    } else {
        // MIME identifiers are standardized technical data. Keep the exact
        // identifier as a qualifier instead of turning it into English prose
        // (e.g. "PNG images") that bypasses the translation tables.
        format!("{category} ({top}/{sub})")
    }
}
