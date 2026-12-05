//! DirectWrite fonts and paragraph layout behind [`crate::graphics::text`],
//! and the UI thread's font resources.
//!
//! [`FontContext`] owns font discovery and the shared paragraph collection;
//! callers supply the manager, so this module never chooses system fonts or
//! application styles. Clones share one lazily initialized collection. Keep a
//! context on its owning UI thread.
//!
//! Text styles and paragraph styles are plain values here; DirectWrite
//! objects are only created when a paragraph is laid out (see
//! [`paragraph`]). Font families resolve against the bundled faces first and
//! then the system's, mirroring Skia's asset font manager in front of the
//! platform one. Generic CSS family names map to the Windows fonts Skia's
//! DirectWrite font manager picks for them.

mod layout_cache;
mod paragraph;
mod render;

use crate::graphics::{
    Color, Paint,
    backends::direct2d::{self, factories},
    text::{
        FontEdging, FontMetrics, FontStyle, LayoutLocale, Slant, TextAlign, TextDecoration,
        TextDirection,
    },
};
use livesplit_core::rendering::{TEXT_FONT, TIMER_FONT};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::DWRITE_E_FILEFORMAT,
        Graphics::DirectWrite::{
            DWRITE_FONT_METRICS, DWRITE_FONT_SIMULATIONS_BOLD, DWRITE_FONT_SIMULATIONS_NONE,
            DWRITE_FONT_SIMULATIONS_OBLIQUE, DWRITE_FONT_STRETCH, DWRITE_FONT_STYLE,
            DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STYLE_OBLIQUE,
            DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, IDWriteFontCollection1, IDWriteFontFace3,
            IDWriteFontFamily, IDWriteLocalizedStrings, IDWriteTextRenderer,
        },
    },
    core::HSTRING,
};

pub use paragraph::{Paragraph, ParagraphBuilder};

/// The font size of a new text style, matching Skia's paragraph default.
const DEFAULT_FONT_SIZE: f32 = 14.0;

/// The locale whose names identify font families in the GUI. Family names
/// are internal identifiers, not displayed text, so this is fixed; paragraphs
/// are laid out for their font context's locale instead.
const FAMILY_NAME_LOCALE: &str = "en-us";

/// The system's font discovery and matching. Cloning shares the manager.
#[derive(Clone)]
pub struct FontMgr(Option<IDWriteFontCollection1>);

impl Default for FontMgr {
    fn default() -> Self {
        Self::new()
    }
}

impl FontMgr {
    /// The platform's installed fonts.
    pub fn new() -> Self {
        let mut collection = None;
        // SAFETY: The out parameter is valid for the call.
        let result = unsafe {
            factories()
                .dwrite
                .GetSystemFontCollection(false, &mut collection, false)
        };
        Self(direct2d::reported(result, "read the system fonts").and(collection))
    }

    /// A manager without any fonts, for tests that must not depend on the
    /// machine's fonts. It cannot decode font data either.
    pub fn empty() -> Self {
        Self(None)
    }

    /// Every installed family name, in the platform's order.
    pub fn family_names(&self) -> impl Iterator<Item = String> + '_ {
        let count = self
            .0
            .as_ref()
            // SAFETY: The collection is live.
            .map_or(0, |collection| unsafe { collection.GetFontFamilyCount() });
        (0..count).filter_map(move |index| {
            let collection = self.0.as_ref()?;
            // SAFETY: The index is below the family count.
            let family = direct2d::reported(
                unsafe { collection.GetFontFamily(index) },
                "read a system font family",
            )?;
            family_name(&family)
        })
    }

    /// The installed face of `family` closest to `style`, if the family exists.
    pub fn match_family_style(&self, family: &str, style: FontStyle) -> Option<Typeface> {
        let collection = self.0.as_ref()?;
        let family = find_family(collection, family)?;
        let (weight, stretch, slant) = native_style(style);
        // SAFETY: The family is live; the style values are plain enums.
        let font = direct2d::reported(
            unsafe { family.GetFirstMatchingFont(weight, stretch, slant) },
            "match a font",
        )?;
        // SAFETY: The font is live.
        let face = direct2d::reported(unsafe { font.CreateFontFace() }, "open a font face")?;
        Typeface::new(&face, collection.clone())
    }

    /// Decode a font file (TrueType, OpenType or a collection, picking face
    /// `index`). `None` when the data is not a font this manager can decode.
    pub fn new_from_bytes(&self, bytes: &[u8], index: Option<u32>) -> Option<Typeface> {
        // Like Skia's empty manager, an empty one decodes nothing. Empty data
        // is no font either; DirectWrite would reject it as an invalid
        // argument, which reads like a native failure.
        self.0.as_ref()?;
        if bytes.is_empty() {
            return None;
        }

        let fonts = factories();
        // A null owner makes DirectWrite copy the data, so the typeface does
        // not borrow `bytes`.
        // SAFETY: `bytes` is valid for its length during the call.
        let file = unsafe {
            fonts.font_loader.CreateInMemoryFontFileReference(
                &fonts.dwrite,
                bytes.as_ptr().cast(),
                u32::try_from(bytes.len()).ok()?,
                None,
            )
        };
        let file = direct2d::reported(file, "load font data")?;

        // SAFETY: The builder and file are live; an unsupported file fails.
        let set = unsafe {
            let builder =
                direct2d::reported(fonts.dwrite.CreateFontSetBuilder(), "build a font set")?;
            decoded(builder.AddFontFile(&file), "analyze font data")?;
            direct2d::reported(builder.CreateFontSet(), "build a font set")?
        };
        // SAFETY: The set is live and the index is checked against its count.
        let face = unsafe {
            let index = index.unwrap_or(0);
            if index >= set.GetFontCount() {
                return None;
            }
            let reference = direct2d::reported(set.GetFontFaceReference(index), "read a font")?;
            decoded(reference.CreateFontFace(), "open a decoded font")?
        };
        // SAFETY: The set is live.
        let collection = direct2d::reported(
            unsafe { fonts.dwrite.CreateFontCollectionFromFontSet(&set) },
            "collect decoded fonts",
        )?;
        Typeface::new(&face.into(), collection)
    }

    /// The face the platform uses when no family is requested, or `None`
    /// when the manager has no usable fonts at all.
    pub fn default_typeface(&self, style: FontStyle) -> Option<Typeface> {
        self.match_family_style(&message_font_family(), style)
    }
}

/// `result`'s value, or `None` without a report when DirectWrite rejected
/// the data as no font it can decode (the documented `None` of
/// [`FontMgr::new_from_bytes`]); any other failure is reported as a native
/// one (see [`direct2d::reported`]).
fn decoded<T>(result: windows::core::Result<T>, operation: &str) -> Option<T> {
    match result {
        Err(error) if error.code() == DWRITE_E_FILEFORMAT => None,
        result => direct2d::reported(result, operation),
    }
}

/// The family of Windows' message font, which Skia's DirectWrite font
/// manager uses as its default ("Segoe UI" on current Windows versions).
fn message_font_family() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SystemParametersInfoW,
    };

    // SAFETY: An all-zero NONCLIENTMETRICSW is a valid value to fill.
    let mut metrics: NONCLIENTMETRICSW = unsafe { std::mem::zeroed() };
    metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
    // SAFETY: The buffer is a NONCLIENTMETRICSW of the size passed.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
        )
    } != 0;
    let name = &metrics.lfMessageFont.lfFaceName;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    if ok && len > 0 {
        String::from_utf16_lossy(&name[..len])
    } else {
        "Segoe UI".to_owned()
    }
}

/// One font face. Cloning shares the face.
#[derive(Clone)]
pub struct Typeface(Rc<TypefaceData>);

struct TypefaceData {
    face: IDWriteFontFace3,
    family: String,
    /// A collection containing the face under `family`, so layouts can
    /// select exactly this face by name.
    collection: IDWriteFontCollection1,
    weight: DWRITE_FONT_WEIGHT,
    stretch: DWRITE_FONT_STRETCH,
    style: DWRITE_FONT_STYLE,
}

impl Typeface {
    fn new(
        face: &windows::Win32::Graphics::DirectWrite::IDWriteFontFace,
        collection: IDWriteFontCollection1,
    ) -> Option<Self> {
        use windows::core::Interface;

        let face: IDWriteFontFace3 = direct2d::reported(face.cast(), "read a font face")?;
        // SAFETY: The face is live; these are plain queries.
        let (names, weight, stretch, style) = unsafe {
            (
                direct2d::reported(face.GetFamilyNames(), "read a font's family names")?,
                face.GetWeight(),
                face.GetStretch(),
                face.GetStyle(),
            )
        };
        Some(Self(Rc::new(TypefaceData {
            face,
            family: localized_string(&names)?,
            collection,
            weight,
            stretch,
            style,
        })))
    }

    pub fn family_name(&self) -> String {
        self.0.family.clone()
    }

    /// The face's vertical metrics at `size`, in Skia's sign convention
    /// (ascent and top negative, above the baseline).
    fn metrics(&self, size: f32) -> FontMetrics {
        face_metrics(&self.0.face, size)
    }
}

fn face_metrics(face: &IDWriteFontFace3, size: f32) -> FontMetrics {
    use windows::Win32::Graphics::DirectWrite::DWRITE_FONT_METRICS1;

    let mut metrics = DWRITE_FONT_METRICS1::default();
    // SAFETY: The face is live and the out parameter valid.
    unsafe { face.GetMetrics(&mut metrics) };
    let base: &DWRITE_FONT_METRICS = &metrics.Base;
    let scale = size / f32::from(base.designUnitsPerEm.max(1));
    FontMetrics {
        top: -f32::from(metrics.glyphBoxTop) * scale,
        ascent: -f32::from(base.ascent) * scale,
        descent: f32::from(base.descent) * scale,
        bottom: -f32::from(metrics.glyphBoxBottom) * scale,
        leading: f32::from(base.lineGap) * scale,
    }
}

/// The English name of a localized string list, or its first name.
fn localized_string(strings: &IDWriteLocalizedStrings) -> Option<String> {
    let mut index = 0;
    let mut exists = false.into();
    // SAFETY: The strings are live; the locale name is a valid C string.
    let len = unsafe {
        strings
            .FindLocaleName(&HSTRING::from(FAMILY_NAME_LOCALE), &mut index, &mut exists)
            .and_then(|()| {
                if !exists.as_bool() {
                    index = 0;
                }
                strings.GetStringLength(index)
            })
    };
    let len = direct2d::reported(len, "read a font name")? as usize;
    let mut buffer = vec![0; len + 1];
    // SAFETY: The buffer holds the string and its terminator.
    let read = unsafe { strings.GetString(index, &mut buffer) };
    direct2d::reported(read, "read a font name")?;
    Some(String::from_utf16_lossy(&buffer[..len]))
}

fn family_name(family: &IDWriteFontFamily) -> Option<String> {
    // SAFETY: The family is live.
    localized_string(&direct2d::reported(
        unsafe { family.GetFamilyNames() },
        "read a font's family names",
    )?)
}

fn find_family(collection: &IDWriteFontCollection1, name: &str) -> Option<IDWriteFontFamily> {
    let mut index = 0;
    let mut exists = false.into();
    // SAFETY: The collection is live; the name is a valid C string.
    let found = unsafe { collection.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists) };
    direct2d::reported(found, "look up a font family")?;
    // A family the collection lacks is a legitimate absence.
    if !exists.as_bool() {
        return None;
    }

    // SAFETY: The index is the one the collection just reported.
    let family = unsafe { collection.GetFontFamily(index) };
    direct2d::reported(family, "read a font family").map(Into::into)
}

fn face_style(
    weight: DWRITE_FONT_WEIGHT,
    stretch: DWRITE_FONT_STRETCH,
    style: DWRITE_FONT_STYLE,
) -> FontStyle {
    FontStyle::new(
        weight.0.into(),
        stretch.0.into(),
        match style {
            DWRITE_FONT_STYLE_ITALIC => Slant::Italic,
            DWRITE_FONT_STYLE_OBLIQUE => Slant::Oblique,
            _ => Slant::Upright,
        },
    )
}

fn native_style(style: FontStyle) -> (DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH, DWRITE_FONT_STYLE) {
    // DirectWrite stretches use the same 1–9 scale as the graphics widths.
    (
        DWRITE_FONT_WEIGHT(i32::from(style.weight()).clamp(1, 999)),
        DWRITE_FONT_STRETCH(i32::from(style.width()).clamp(1, 9)),
        match style.slant() {
            Slant::Upright => DWRITE_FONT_STYLE_NORMAL,
            Slant::Italic => DWRITE_FONT_STYLE_ITALIC,
            Slant::Oblique => DWRITE_FONT_STYLE_OBLIQUE,
        },
    )
}

/// The Windows family Skia's DirectWrite font manager resolves a generic CSS
/// family to, or the name itself.
fn generic_family(name: &str) -> &str {
    match name {
        "sans-serif" | "system-ui" => "Segoe UI",
        "serif" => "Times New Roman",
        "monospace" => "Courier New",
        "cursive" => "Comic Sans MS",
        "fantasy" => "Impact",
        _ => name,
    }
}

/// Fonts available to paragraphs: the bundled faces first, then the system's,
/// with fallback for characters neither covers. Cloning shares the collection.
/// Paragraphs built with it are laid out for the locale its font context had
/// when it was obtained.
#[derive(Clone)]
pub struct FontCollection {
    shared: Rc<Collections>,
    locale: Rc<str>,
}

struct Collections {
    /// Bundled faces by the family names the GUI requests them under.
    bundled: Vec<(&'static str, Typeface)>,
    system: Option<IDWriteFontCollection1>,
    /// One stateless renderer serves every paragraph of the collection.
    renderer: IDWriteTextRenderer,
    /// Shaped layouts shared by equal paragraphs; see [`layout_cache`].
    layouts: RefCell<paragraph::Layouts>,
}

/// A family resolved to a DirectWrite collection, name and face style.
#[derive(Clone)]
struct ResolvedFont {
    collection: Option<IDWriteFontCollection1>,
    family: HSTRING,
    weight: DWRITE_FONT_WEIGHT,
    stretch: DWRITE_FONT_STRETCH,
    style: DWRITE_FONT_STYLE,
    /// Baseline-relative metrics per unit of font size, shared by paragraph
    /// layout and paints anchored to the resolved face.
    metrics: FontMetrics,
}

impl FontCollection {
    /// The top and bottom of the primary face's glyph box relative to the
    /// baseline, at the requested size. Both are zero if no face resolves.
    pub fn font_vertical_bounds(&self, style: &TextStyle) -> [f32; 2] {
        let metrics = self.resolve(style).metrics;
        [
            metrics.top * style.font_size,
            metrics.bottom * style.font_size,
        ]
    }

    /// The font `style` selects: its typeface, else the first of its
    /// families that a bundled face or the system provides, else the system
    /// default family.
    fn resolve(&self, style: &TextStyle) -> ResolvedFont {
        if let Some(typeface) = &style.typeface {
            return resolved_typeface(typeface, style.font_style);
        }

        let (weight, stretch, slant) = native_style(style.font_style);
        for family in &style.families {
            if let Some((_, typeface)) = self.shared.bundled.iter().find(|(name, _)| name == family)
            {
                return resolved_typeface(typeface, style.font_style);
            }

            let family = generic_family(family);
            if let Some(system) = &self.shared.system
                && let Some(found) = find_family(system, family)
            {
                return self.resolved_system(system, &found, family, weight, stretch, slant);
            }
        }

        let family = message_font_family();
        match &self.shared.system {
            Some(system) => match find_family(system, &family) {
                Some(found) => {
                    self.resolved_system(system, &found, &family, weight, stretch, slant)
                }
                None => unresolved(&family, weight, stretch, slant),
            },
            None => unresolved(&family, weight, stretch, slant),
        }
    }

    fn resolved_system(
        &self,
        system: &IDWriteFontCollection1,
        family: &IDWriteFontFamily,
        name: &str,
        weight: DWRITE_FONT_WEIGHT,
        stretch: DWRITE_FONT_STRETCH,
        style: DWRITE_FONT_STYLE,
    ) -> ResolvedFont {
        // SAFETY: The family is live; the style values are plain enums.
        let face = unsafe { family.GetFirstMatchingFont(weight, stretch, style) }
            .and_then(|font| unsafe { font.CreateFontFace() })
            .and_then(|face| windows::core::Interface::cast::<IDWriteFontFace3>(&face));
        let face = direct2d::reported(face, "open a matched font");
        let metrics = face.map(|face| face_metrics(&face, 1.0));
        ResolvedFont {
            collection: Some(system.clone()),
            family: HSTRING::from(name),
            weight,
            stretch,
            style,
            metrics: metrics.unwrap_or_default(),
        }
    }

    pub(crate) fn renderer(&self) -> &IDWriteTextRenderer {
        &self.shared.renderer
    }

    /// The layouts shared by equal paragraphs of this collection.
    fn layouts(&self) -> &RefCell<paragraph::Layouts> {
        &self.shared.layouts
    }
}

/// Bind an explicit face by its native family name and collection.
fn resolved_typeface(typeface: &Typeface, requested: FontStyle) -> ResolvedFont {
    let data = &typeface.0;
    let (weight, stretch, style) = typeface_request(typeface, requested);
    let metrics = typeface.metrics(1.0);
    ResolvedFont {
        collection: Some(data.collection.clone()),
        family: HSTRING::from(data.family.as_str()),
        weight,
        stretch,
        style,
        metrics,
    }
}

/// DirectWrite selects explicit faces by family and style. Keep the face's
/// own stretch and preserve its weight and slant unless the caller asks for
/// emboldening or for an upright face to be slanted. This lets regular-only
/// bundled fonts use DirectWrite's simulations. An installed family can
/// also satisfy the same request with a real face. Use the same request
/// when querying chooser hints and when creating the text layout.
fn typeface_request(
    typeface: &Typeface,
    requested: FontStyle,
) -> (DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH, DWRITE_FONT_STYLE) {
    let data = &typeface.0;
    let (wanted_weight, _, wanted_style) = native_style(requested);
    let weight = if requested.weight().needs_emboldening(data.weight.0.into()) {
        wanted_weight
    } else {
        data.weight
    };
    let style = if data.style == DWRITE_FONT_STYLE_NORMAL {
        wanted_style
    } else {
        data.style
    };

    (weight, data.stretch, style)
}

/// The native family used for shaping, with an explicit face for asset aliases.
pub(crate) struct FamilyMatcher {
    family: IDWriteFontFamily,
    bundled: Option<Typeface>,
}

impl FamilyMatcher {
    pub(crate) fn advertised_styles(&mut self) -> Vec<FontStyle> {
        // SAFETY: Each index comes from the live family's own count. The
        // getters read value properties of a font retained for this iteration.
        unsafe {
            (0..self.family.GetFontCount())
                .filter_map(|i| {
                    let font =
                        direct2d::reported(self.family.GetFont(i), "read a family's font styles")?;
                    (font.GetSimulations() == DWRITE_FONT_SIMULATIONS_NONE)
                        .then(|| face_style(font.GetWeight(), font.GetStretch(), font.GetStyle()))
                })
                .collect()
        }
    }

    pub(crate) fn rendered_style(&mut self, requested: FontStyle) -> Option<FontStyle> {
        let (weight, width, slant) = match &self.bundled {
            Some(face) => typeface_request(face, requested),
            None => native_style(requested),
        };
        // SAFETY: The family is live and the input values are plain enums.
        let font = direct2d::reported(
            unsafe { self.family.GetFirstMatchingFont(weight, width, slant) },
            "match a font variant",
        )?;
        // SAFETY: These properties describe the matched font, including
        // DirectWrite's simulated face when one was selected.
        unsafe {
            let simulations = font.GetSimulations();
            // DirectWrite exposes a single bold simulation. Several requested
            // weights can select it, but only Bold names the resulting style.
            let weight = if simulations.contains(DWRITE_FONT_SIMULATIONS_BOLD) {
                DWRITE_FONT_WEIGHT_BOLD
            } else {
                font.GetWeight()
            };
            let slant = if simulations.contains(DWRITE_FONT_SIMULATIONS_OBLIQUE) {
                DWRITE_FONT_STYLE_OBLIQUE
            } else {
                font.GetStyle()
            };
            Some(face_style(weight, font.GetStretch(), slant))
        }
    }
}

/// A family no collection has: DirectWrite falls back to its own default.
fn unresolved(
    family: &str,
    weight: DWRITE_FONT_WEIGHT,
    stretch: DWRITE_FONT_STRETCH,
    style: DWRITE_FONT_STYLE,
) -> ResolvedFont {
    ResolvedFont {
        collection: None,
        family: HSTRING::from(family),
        weight,
        stretch,
        style,
        metrics: FontMetrics::default(),
    }
}

/// Font manager and cached paragraph resources for one UI resource domain.
///
/// Clones share resources without discovering or decoding fonts again; constructing
/// another context creates an independent collection, even with the same manager.
/// `Rc` keeps the collection confined to the UI thread.
#[derive(Clone)]
pub struct FontContext(Rc<FontResources>);

struct FontResources {
    manager: FontMgr,
    collection: OnceCell<Rc<Collections>>,
    locale: LayoutLocale,
}

impl FontContext {
    /// Retain an explicitly supplied manager without scanning fonts or decoding
    /// assets. Typography users must supply a manager that can decode bundled fonts.
    pub fn new(manager: FontMgr) -> Self {
        Self(Rc::new(FontResources {
            manager,
            collection: OnceCell::new(),
            locale: LayoutLocale::new(),
        }))
    }

    /// Lay out paragraphs built from now on for `locale`, a BCP 47 tag such as
    /// `ja-JP` or `zh-Hant`: the application's UI language. DirectWrite picks
    /// fallback fonts and shapes for it, which decides the glyph forms of Han
    /// characters shared by Chinese, Japanese and Korean. Paragraphs already
    /// built keep their locale: the GUI's caches of shaped text compare
    /// [`FontContext::locale_generation`] and shape again, while an application
    /// rebuilds the paragraphs it keeps itself.
    pub fn set_locale(&self, locale: &str) {
        self.0.locale.set(locale);
    }

    /// The locale new paragraphs are laid out for, as last set.
    pub fn locale(&self) -> Rc<str> {
        self.0.locale.tag()
    }

    /// Changes whenever [`FontContext::set_locale`] changes the locale, so a
    /// cache can tell that its paragraphs were laid out for another language.
    pub fn locale_generation(&self) -> u64 {
        self.0.locale.generation()
    }

    /// Borrow the originating manager for family enumeration and typeface matching.
    /// These operations do not initialize the paragraph collection.
    pub fn manager(&self) -> &FontMgr {
        &self.0.manager
    }

    /// Immutable resource identity for layout caches. Equal managers in separate
    /// contexts still have independent fallback collections.
    pub(crate) fn shares_resources(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn family_matcher(&self, family: &str) -> Option<FamilyMatcher> {
        let collection = self.collection();
        if let Some((_, face)) = collection
            .shared
            .bundled
            .iter()
            .find(|(name, _)| *name == family)
        {
            return Some(FamilyMatcher {
                family: find_family(&face.0.collection, &face.0.family)?,
                bundled: Some(face.clone()),
            });
        }
        Some(FamilyMatcher {
            family: find_family(collection.shared.system.as_ref()?, generic_family(family))?,
            bundled: None,
        })
    }

    /// Share the paragraph collection, initializing embedded families once.
    ///
    /// # Panics
    /// Panics if the supplied manager cannot decode the valid bundled font assets.
    /// The runtime validates its manager before warming this resource.
    pub fn collection(&self) -> FontCollection {
        let shared = self
            .0
            .collection
            .get_or_init(|| {
                let manager = self.manager();
                let bundled = vec![
                    (
                        "Fira Sans",
                        embedded_typeface(manager, TEXT_FONT, "Fira Sans"),
                    ),
                    (
                        "LiveSplit Timer",
                        embedded_typeface(manager, TIMER_FONT, "LiveSplit Timer"),
                    ),
                ];
                Rc::new(Collections {
                    bundled,
                    system: manager.0.clone(),
                    renderer: render::renderer(),
                    layouts: RefCell::default(),
                })
            })
            .clone();
        FontCollection {
            shared,
            locale: self.0.locale.tag(),
        }
    }
}

fn embedded_typeface(font_manager: &FontMgr, font_data: &[u8], family_name: &str) -> Typeface {
    font_manager
        .new_from_bytes(font_data, None)
        .unwrap_or_else(|| panic!("embedded {family_name} font should load"))
}

/// The look of a run of text: font, size, color, decoration and features.
/// Cloning copies the style.
#[derive(Clone)]
pub struct TextStyle {
    font_size: f32,
    color: Color,
    foreground: Option<Paint>,
    families: Vec<String>,
    font_style: FontStyle,
    typeface: Option<Typeface>,
    decoration: TextDecoration,
    edging: FontEdging,
    /// OpenType feature tags and values, applied in order.
    features: Vec<([u8; 4], u32)>,
    /// A locale of its own, overriding the font context's for this run.
    locale: Option<Rc<str>>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl TextStyle {
    /// White, 14 units, the collection's default family, as in Skia.
    pub fn new() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            color: Color::WHITE,
            foreground: None,
            families: vec!["sans-serif".to_owned()],
            font_style: FontStyle::default(),
            typeface: None,
            decoration: TextDecoration::NO_DECORATION,
            edging: FontEdging::default(),
            features: Vec::new(),
            locale: None,
        }
    }

    pub fn font_size(&self) -> f32 {
        self.font_size
    }

    pub fn set_font_size(&mut self, size: f32) -> &mut Self {
        self.font_size = size;
        self
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: impl Into<Color>) -> &mut Self {
        self.color = color.into();
        self
    }

    /// Paint glyphs with `paint` (a gradient, for example) instead of the color.
    pub fn set_foreground_paint(&mut self, paint: &Paint) -> &mut Self {
        self.foreground = Some(*paint);
        self
    }

    /// Lay out this style's text for `locale` (a BCP 47 tag) instead of the
    /// font context's: for text whose language does not follow the UI, such
    /// as symbols whose fallback glyph should look the same in every language.
    pub fn set_locale(&mut self, locale: &str) -> &mut Self {
        self.locale = Some(locale.into());
        self
    }

    /// The locale this style names itself, if any.
    pub fn locale(&self) -> Option<&str> {
        self.locale.as_deref()
    }

    /// Families in preference order; characters none of them covers fall back
    /// to other installed fonts.
    pub fn set_font_families(&mut self, families: &[impl AsRef<str>]) -> &mut Self {
        self.families = families
            .iter()
            .map(|family| family.as_ref().to_owned())
            .collect();
        self
    }

    pub fn set_font_style(&mut self, style: FontStyle) -> &mut Self {
        self.font_style = style;
        self
    }

    /// Prefer this exact face over the families' matches.
    pub fn set_typeface(&mut self, typeface: impl Into<Option<Typeface>>) -> &mut Self {
        self.typeface = typeface.into();
        self
    }

    pub fn set_decoration_type(&mut self, decoration: TextDecoration) -> &mut Self {
        self.decoration = decoration;
        self
    }

    pub fn set_font_edging(&mut self, edging: FontEdging) -> &mut Self {
        self.edging = edging;
        self
    }

    /// Position glyphs at fractional pixel offsets instead of whole pixels.
    /// DirectWrite's natural layout always positions glyphs fractionally.
    pub fn set_subpixel(&mut self, _subpixel: bool) -> &mut Self {
        self
    }

    /// Set an OpenType feature such as `"tnum"` (1 enables, 0 disables).
    /// Tags that are not four ASCII characters are ignored, as by Skia.
    pub fn add_font_feature(&mut self, feature: impl AsRef<str>, value: i32) {
        if let Ok(tag) = <[u8; 4]>::try_from(feature.as_ref().as_bytes()) {
            self.features
                .push((tag, u32::try_from(value).unwrap_or_default()));
        }
    }

    /// The vertical metrics of the style's typeface at its size. Like Skia,
    /// a style without an explicit typeface reports zeros.
    pub fn font_metrics(&self) -> FontMetrics {
        self.typeface
            .as_ref()
            .map_or_else(FontMetrics::default, |typeface| {
                typeface.metrics(self.font_size)
            })
    }

    /// The paint glyphs are drawn with.
    fn paint(&self) -> Paint {
        self.foreground.unwrap_or_else(|| {
            let mut paint = Paint::default();
            paint.set_color(self.color).set_anti_alias(true);
            paint
        })
    }
}

/// Paragraph-wide settings: the default style, alignment and line limits.
#[derive(Clone, Default)]
pub struct ParagraphStyle {
    text_style: TextStyle,
    direction: TextDirection,
    align: TextAlign,
    max_lines: Option<usize>,
    ellipsis: Option<String>,
}

impl ParagraphStyle {
    pub fn new() -> Self {
        Self::default()
    }

    /// The style of text outside any pushed style, and of the line metrics of
    /// empty lines.
    pub fn set_text_style(&mut self, style: &TextStyle) -> &mut Self {
        self.text_style = style.clone();
        self
    }

    pub fn set_text_align(&mut self, align: TextAlign) -> &mut Self {
        self.align = align;
        self
    }

    /// Resolve neutral characters and embedded runs against this paragraph direction.
    pub fn set_text_direction(&mut self, direction: TextDirection) -> &mut Self {
        self.direction = direction;
        self
    }

    /// Lay out at most this many lines; `None` is unlimited.
    pub fn set_max_lines(&mut self, lines: impl Into<Option<usize>>) -> &mut Self {
        self.max_lines = lines.into();
        self
    }

    /// Text that ends the last line when the paragraph is cut short, by the
    /// line limit or by a single line that does not fit. DirectWrite always
    /// ends trimmed lines with U+2026 HORIZONTAL ELLIPSIS, the only ellipsis
    /// the GUI uses; any non-empty string enables it.
    pub fn set_ellipsis(&mut self, ellipsis: impl AsRef<str>) -> &mut Self {
        let ellipsis = ellipsis.as_ref();
        self.ellipsis = (!ellipsis.is_empty()).then(|| ellipsis.to_owned());
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::text::FontMgr;
    use livesplit_core::rendering::TEXT_FONT;

    #[test]
    fn data_that_is_no_font_decodes_to_nothing() {
        // Empty, arbitrary and truncated data are no font: `None`, as with
        // Skia, and DirectWrite's format rejection is not reported as a
        // native failure. A valid font decodes, and an index past its faces
        // is no face either.
        let manager = FontMgr::new();
        let truncated = &TEXT_FONT[..TEXT_FONT.len() / 2];
        for data in [&[][..], b"definitely not a font", truncated] {
            assert!(manager.new_from_bytes(data, None).is_none());
        }
        assert!(manager.new_from_bytes(TEXT_FONT, None).is_some());
        assert!(manager.new_from_bytes(TEXT_FONT, Some(1)).is_none());
    }
}
