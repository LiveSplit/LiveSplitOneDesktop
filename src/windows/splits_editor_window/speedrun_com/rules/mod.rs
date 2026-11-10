//! Retained rule documents and decoded image snapshots for one editor window.
//! The application image service owns network scheduling; this boundary decodes
//! completed bodies with explicit memory limits and creates generic GUI content.
//! No layout or drawing callback starts work. All retained state is UI-thread only.

use crate::{
    browser,
    speedrun_com::{GameInfo, Integration, images::Images, rules},
};
use livesplit_core::{Lang, run::RunMetadata};
use livesplit_gui::{
    BackgroundExecutor, BackgroundTask, diagnostics,
    graphics::{AlphaType, ColorType, Image, ImageInfo},
    markdown::Document,
    widgets::{MarkdownImageHandle, MarkdownImages},
};
use std::{
    collections::VecDeque,
    io::Cursor,
    mem::{self, Discriminant},
    sync::Arc,
};
use tokio::task;

// A rules page can contain arbitrary images. Bound decoded pixels as well as
// Core's encoded-body limit, and retain at most 64 MiB across the current page.
const MAX_IMAGE_DIMENSION: u32 = 4096;
const MAX_DECODED_BYTES: u64 = 64 * 1024 * 1024;

type DecodedImage = Result<(Image, u64), String>;

#[derive(PartialEq, Eq)]
struct Key {
    game: String,
    category: String,
    variables: Vec<(String, String)>,
    language: Discriminant<Lang>,
}

#[derive(Default)]
pub struct View {
    key: Option<Key>,
    pub document: Arc<Document>,
    pub images: Arc<MarkdownImages>,
    pub image_handle: MarkdownImageHandle,
    downloads: Images,
    waiting: VecDeque<(String, Vec<u8>)>,
    decoding: Option<(String, BackgroundTask<DecodedImage>)>,
    executor: Option<BackgroundExecutor>,
    link: Option<BackgroundTask<Result<(), String>>>,
}

pub struct Completion {
    pub changed: bool,
    pub link_failed: bool,
}

impl View {
    pub fn enable_background(&mut self, executor: BackgroundExecutor) {
        self.executor = Some(executor);
    }

    pub fn sync(
        &mut self,
        info: Option<&GameInfo>,
        category: &str,
        metadata: &RunMetadata,
        language: Lang,
        integration: &Integration,
        visible: bool,
    ) {
        let key = info.map(|info| Key {
            game: info.game.header.id.clone(),
            category: category.into(),
            variables: metadata
                .speedrun_com_variables()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            language: mem::discriminant(&language),
        });

        if key != self.key {
            self.document = Arc::new(info.map_or_else(Document::default, |info| {
                rules::document(info, category, metadata, language)
            }));
            self.key = key;
        }

        if !integration.enabled() {
            self.downloads.clear();
            self.images = Arc::default();
            self.image_handle.replace(self.images.clone());
            self.waiting.clear();
            self.decoding = None;
            self.link = None;

            return;
        }

        if visible || self.loading_images() || self.downloads.failed() {
            self.downloads
                .sync(self.document.images(), |url| integration.image(url));

            self.waiting.retain(|(url, _)| self.downloads.contains(url));

            if self
                .decoding
                .as_ref()
                .is_some_and(|(url, _)| !self.downloads.contains(url))
            {
                self.decoding = None;
            }

            if self.images.keys().any(|url| !self.downloads.contains(url)) {
                Arc::make_mut(&mut self.images).retain(|url, _| self.downloads.contains(url));
                self.image_handle.replace(self.images.clone());
            }
        }
    }

    pub fn loading_images(&self) -> bool {
        self.downloads.loading() || !self.waiting.is_empty() || self.decoding.is_some()
    }

    pub fn failed_images(&self) -> bool {
        self.downloads.failed()
    }

    pub fn retry_images(&mut self) {
        self.downloads.retry();
    }

    /// Fail an image of the rules as a download or decode would.
    #[cfg(test)]
    pub fn reject_image(&mut self, url: &str) {
        self.downloads.sync(std::iter::once(url), |_| None);
        self.downloads.reject(url);
    }

    pub fn open_link(&mut self, url: String) -> bool {
        let Some(executor) = &self.executor else {
            return false;
        };

        self.link = Some(executor.spawn(async move {
            task::spawn_blocking(move || browser::open(&url))
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
        }));

        true
    }

    pub fn take_results(&mut self) -> Completion {
        let (mut changed, ready) = self.downloads.take_results();
        self.waiting.extend(ready);

        if let Some((url, result)) = self
            .decoding
            .as_mut()
            .and_then(|(url, task)| task.take_result().map(|result| (url.clone(), result)))
        {
            self.decoding = None;
            changed = true;

            match result
                .map_err(|error| error.to_string())
                .and_then(|result| result)
            {
                Ok((image, bytes)) => {
                    debug_assert!(bytes <= MAX_DECODED_BYTES);

                    // Content changes clone at most the service's bounded set of
                    // reference-counted image handles, never their pixel buffers.
                    Arc::make_mut(&mut self.images).insert(url, image);
                    self.image_handle.replace(self.images.clone());
                }
                Err(error) => {
                    diagnostics::report(format_args!("Speedrun.com rule image: {error}"));
                    self.downloads.reject(&url);
                }
            }
        }

        self.start_decoder();

        let mut link_failed = false;

        if let Some(result) = self.link.as_mut().and_then(BackgroundTask::take_result) {
            self.link = None;
            changed = true;

            if let Err(error) = result
                .map_err(|error| error.to_string())
                .and_then(|result| result)
            {
                diagnostics::report(format_args!("Rules link: {error}"));
                link_failed = true;
            }
        }

        Completion {
            changed,
            link_failed,
        }
    }

    fn start_decoder(&mut self) {
        if self.decoding.is_some() {
            return;
        }

        let Some(executor) = &self.executor else {
            return;
        };

        let Some((url, bytes)) = self.waiting.pop_front() else {
            return;
        };

        let retained = self
            .images
            .values()
            .map(|image| {
                u64::from(image.width().max(0) as u32) * u64::from(image.height().max(0) as u32) * 4
            })
            .sum::<u64>();
        let budget = MAX_DECODED_BYTES.saturating_sub(retained);

        // Decode one image at a time on the blocking pool. This keeps expensive
        // codecs away from input/painting and makes the page-wide budget exact.
        // Jobs own bytes and CPU-only raster images; cancellation cannot mutate
        // a live widget or retain the native window after it closes.
        self.decoding = Some((
            url,
            executor.spawn(async move {
                task::spawn_blocking(move || decode(bytes, budget))
                    .await
                    .map_err(|error| error.to_string())?
            }),
        ));
    }
}

fn decode(bytes: Vec<u8>, budget: u64) -> Result<(Image, u64), String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(budget);
    reader.limits(limits);

    let image = reader
        .decode()
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let (width, height) = image.dimensions();
    let size = u64::from(width) * u64::from(height) * 4;

    if size > budget {
        return Err("decoded image exceeds the rules page memory budget".into());
    }

    let info = ImageInfo::new(
        (width as i32, height as i32),
        ColorType::RGBA8888,
        AlphaType::Unpremul,
    );

    Image::from_pixels(&info, image.as_raw(), width as usize * 4)
        .map(|image| (image, size))
        .ok_or_else(|| "decoded image has an invalid pixel layout".into())
}

#[cfg(test)]
mod tests {
    //! CPU-only image decoding respects both page memory and dimension limits.

    use super::*;

    #[track_caller]
    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::DynamicImage::new_rgba8(width, height);
        let mut encoded = Cursor::new(Vec::new());
        image
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();

        encoded.into_inner()
    }

    #[test]
    fn decoding_rejects_invalid_oversized_and_over_budget_images() {
        assert!(decode(vec![0, 1, 2], MAX_DECODED_BYTES).is_err());
        assert!(decode(png(MAX_IMAGE_DIMENSION + 1, 1), MAX_DECODED_BYTES).is_err());
        assert!(decode(png(4, 4), 1).is_err());

        let (image, bytes) = decode(png(4, 4), MAX_DECODED_BYTES).unwrap();
        assert_eq!((image.width(), image.height(), bytes), (4, 4, 64));
    }
}
