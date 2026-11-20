//! Window-owned resources for remote images in selectable documents and profile
//! links. Callers supply the visible URLs and a permitted request starter.
//! Background completion publishes raster snapshots; drawing never starts IO.

mod requests;

use crate::document_images::requests::Images;
use livesplit_core::networking::speedrun_com::{Client, Error};
use livesplit_gui::{
    BackgroundExecutor, BackgroundTask, diagnostics,
    graphics::{AlphaType, ColorType, Image, ImageInfo},
    widgets::{MarkdownImageHandle, MarkdownImages},
};
use std::{collections::VecDeque, io::Cursor, sync::Arc};
use tokio::task;

/// Core's HTTPS transport enforces its timeout and encoded response size cap
/// for both rules artwork and avatars. Window owners cancel by dropping jobs.
pub type Download = BackgroundTask<Result<Vec<u8>, Error>>;

pub fn download(client: &Client, executor: &BackgroundExecutor, url: String) -> Download {
    let client = client.clone();
    executor.spawn(async move { client.image(&url).await })
}

/// Limit images introduced by authored Markdown independently of known avatars.
pub const DOCUMENT_LIMIT: usize = 32;

// A document can contain arbitrary images. Bound decoded pixels as well as
// Core's encoded-body limit, and retain at most 64 MiB across the current page.
const MAX_IMAGE_DIMENSION: u32 = 4096;
const MAX_DECODED_BYTES: u64 = 64 * 1024 * 1024;

type DecodedImage = Result<(Image, u64), String>;

/// A rules view displays request status. A profile grid only repaints when
/// decoded pixels arrive. Both must refill the request queue after progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Idle,
    StatusChanged,
    ImageReady,
}

#[derive(Default)]
pub struct PageImages {
    images: Arc<MarkdownImages>,
    pub image_handle: MarkdownImageHandle,
    downloads: Images,
    waiting: VecDeque<(String, Vec<u8>)>,
    decoding: Option<(String, BackgroundTask<DecodedImage>)>,
    executor: Option<BackgroundExecutor>,
}

impl PageImages {
    pub fn enable_background(&mut self, executor: BackgroundExecutor) {
        self.executor = Some(executor);
    }

    pub fn sync<'a>(
        &mut self,
        limit: usize,
        urls: impl Iterator<Item = &'a str>,
        start: impl FnMut(String) -> Option<Download>,
    ) {
        self.downloads.sync(limit, urls, start);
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

    pub fn clear(&mut self) {
        self.downloads.clear();
        self.images = Arc::default();
        self.image_handle.replace(self.images.clone());
        self.waiting.clear();
        self.decoding = None;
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

    /// Simulate a failed download or decode without starting network work.
    #[cfg(test)]
    pub fn reject_image(&mut self, url: &str) {
        self.downloads.sync(1, std::iter::once(url), |_| None);
        self.downloads.reject(url);
    }

    pub fn take_results(&mut self) -> Progress {
        let (changed, ready) = self.downloads.take_results();
        let mut progress = if changed {
            Progress::StatusChanged
        } else {
            Progress::Idle
        };
        self.waiting.extend(ready);

        if let Some((url, result)) = self
            .decoding
            .as_mut()
            .and_then(|(url, task)| task.take_result().map(|result| (url.clone(), result)))
        {
            self.decoding = None;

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
                    progress = Progress::ImageReady;
                }
                Err(error) => {
                    diagnostics::report(format_args!("Document image: {error}"));
                    self.downloads.reject(&url);
                    progress = Progress::StatusChanged;
                }
            }
        }

        self.start_decoder();

        progress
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
        return Err("decoded image exceeds the document memory budget".into());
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

    #[test]
    fn downloads_wake_the_queue_but_only_decoded_pixels_change_the_picture() {
        use std::time::Duration;
        use tokio::{runtime::Builder, time};

        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        let executor = BackgroundExecutor::for_test_runtime(runtime.handle());
        let mut images = PageImages::default();
        images.enable_background(executor.clone());
        let encoded = png(2, 2);
        images.sync(1, std::iter::once("fixture"), |_| {
            Some(executor.spawn(std::future::ready(Ok(encoded.clone()))))
        });
        assert_eq!(images.take_results(), Progress::Idle);

        runtime.block_on(async {
            time::timeout(Duration::from_secs(5), async {
                for expected in [Progress::StatusChanged, Progress::ImageReady] {
                    loop {
                        task::yield_now().await;
                        let actual = images.take_results();
                        if actual != Progress::Idle {
                            assert_eq!(actual, expected);
                            break;
                        }
                    }
                }
            })
            .await
            .unwrap();
        });
        assert!(images.image_handle.get("fixture").is_some());
        assert_eq!(images.take_results(), Progress::Idle);
    }
}
