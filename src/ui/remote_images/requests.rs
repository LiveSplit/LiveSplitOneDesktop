//! Window-owned, bounded Markdown image requests with explicit retry.
//! This owns request lifetimes and URL deduplication, not decoding or widgets.
//! Callers supply the consent-checked starter and consume each body only once.

use crate::integrations::web_images::Download;
use livesplit_gui::diagnostics;
use std::collections::{HashMap, HashSet};

// Keep arbitrary community documents from creating an unbounded network burst.
const MAX_CONCURRENT: usize = 4;

enum Image {
    Queued,
    Loading(Download),
    Ready,
    Failed,
}

#[derive(Default)]
pub struct Images {
    entries: HashMap<String, Image>,
}

impl Images {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Drop obsolete jobs before filling available slots. Completed resources
    /// stay ready while referenced, including across category/tab changes.
    pub fn sync<'a>(
        &mut self,
        limit: usize,
        urls: impl Iterator<Item = &'a str>,
        mut start: impl FnMut(String) -> Option<Download>,
    ) {
        let mut wanted = HashSet::new();

        for url in urls {
            if wanted.len() == limit {
                break;
            }
            wanted.insert(url);
        }

        self.entries.retain(|url, _| wanted.contains(url.as_str()));

        for url in wanted {
            self.entries.entry(url.to_owned()).or_insert(Image::Queued);
        }

        let mut active = self
            .entries
            .values()
            .filter(|image| matches!(image, Image::Loading(_)))
            .count();

        for (url, image) in &mut self.entries {
            if active == MAX_CONCURRENT {
                break;
            }

            if matches!(image, Image::Queued)
                && let Some(task) = start(url.clone())
            {
                *image = Image::Loading(task);
                active += 1;
            }
        }
    }

    pub fn loading(&self) -> bool {
        self.entries
            .values()
            .any(|image| matches!(image, Image::Queued | Image::Loading(_)))
    }

    pub fn failed(&self) -> bool {
        self.entries
            .values()
            .any(|image| matches!(image, Image::Failed))
    }

    pub fn retry(&mut self) {
        for image in self.entries.values_mut() {
            if matches!(image, Image::Failed) {
                *image = Image::Queued;
            }
        }
    }

    /// Decoding can fail after successful HTTP. Keep that failure retryable,
    /// rather than claiming the missing image loaded successfully.
    pub fn reject(&mut self, url: &str) {
        if let Some(image) = self.entries.get_mut(url) {
            *image = Image::Failed;
        }
    }

    pub fn contains(&self, url: &str) -> bool {
        self.entries.contains_key(url)
    }

    pub fn take_results(&mut self) -> (bool, Vec<(String, Vec<u8>)>) {
        let mut ready = Vec::new();
        let mut changed = false;

        for (url, image) in &mut self.entries {
            let Image::Loading(task) = image else {
                continue;
            };

            if let Some(result) = task.take_result() {
                changed = true;

                match result
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string()))
                {
                    Ok(bytes) => {
                        ready.push((url.clone(), bytes));
                        *image = Image::Ready;
                    }
                    Err(error) => {
                        diagnostics::report(format_args!("Document image download: {error}"));
                        *image = Image::Failed;
                    }
                }
            }
        }

        (changed, ready)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_are_bounded_deduplicated_and_failures_require_explicit_retry() {
        let mut images = Images::default();
        let urls = (0..100)
            .map(|index| format!("https://example.org/{index}.png"))
            .collect::<Vec<_>>();
        images.sync(32, urls.iter().map(String::as_str), |_| None);
        assert_eq!(images.entries.len(), 32);
        let url = urls[0].as_str();
        images.reject(url);
        images.sync(32, urls.iter().map(String::as_str), |_| None);
        assert!(images.failed());
        images.retry();
        assert!(!images.failed() && images.loading());
        images.sync(32, std::iter::repeat_n(url, 8), |_| None);
        assert_eq!(images.entries.len(), 1);
        images.clear();
        assert!(!images.failed() && !images.loading());
    }
}
