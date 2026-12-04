//! Owns the segment/group icon cell and its existing menu publication behavior.
//! Icon decoding and run mutations stay outside this widget. Callers provide the
//! semantic row identity and UI-thread menu handles; an inherited icon retains its
//! existing rendering and menu distinction from an explicitly assigned icon.
//! Menu text reads the supplied language reader at the click boundary; painting
//! does not observe preferences or construct localized actions. Empty-cell text
//! captures the supplied appearance; image geometry and inherited alpha stay fixed.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{fixed_size::FixedSize, image_target::ImageTarget},
        windows::editors::splits::{
            segments::{
                EditorRowTarget,
                table::{
                    SEGMENT_TABLE_ICON_CELL_WIDTH, SegmentRowControls,
                    menu_cell::{MenuCell, Popup},
                    row_height,
                },
            },
            shell::action::{IconTarget, SplitsEditorAction, SplitsEditorCommand},
        },
    },
};
use livesplit_gui::{
    graphics::Image as RasterImage,
    theme::{Appearance, FONT_SIZE_CONTROL},
    widgets::{
        Align, HorizontalAlign, Image, ImageStyle, MenuTarget, PopupMenuHandle, TextBlock,
        TextBlockStyle, VerticalAlign, Widget,
    },
};

#[cfg(test)]
mod appearance_tests;

// Half opacity distinguishes an inherited group icon from the segment's own.
const INHERITED_ICON_ALPHA: u8 = 128;

pub fn segments_table_icon_cell(
    index: EditorRowTarget,
    icon: Option<RasterImage>,
    has_explicit_icon: bool,
    menu: SegmentRowControls,
    language: LanguageHandle,
    appearance: Appearance,
) -> FixedSize<SplitsEditorAction> {
    FixedSize::new(
        ImageTarget::new(
            icon_cell(
                index,
                icon,
                has_explicit_icon,
                menu,
                language.clone(),
                appearance,
            ),
            move |path| {
                SplitsEditorCommand::DropIcon(IconTarget::Row(index), path.to_owned())
                    .with_language(&language)
            },
        ),
        SEGMENT_TABLE_ICON_CELL_WIDTH,
        row_height(appearance),
    )
}

/// Build the interactive content independently of the fixed table column.
fn icon_cell(
    index: EditorRowTarget,
    icon: Option<RasterImage>,
    has_explicit_icon: bool,
    menu: SegmentRowControls,
    language: LanguageHandle,
    appearance: Appearance,
) -> MenuCell<impl Fn(&PopupMenuHandle)> {
    let SegmentRowControls { controls, menu } = menu;
    let source = menu.source_for(index);
    let content: Box<dyn Widget<SplitsEditorAction>> = if let Some(icon) = icon {
        Box::new(
            Align::new(Image::new(icon).with_style(ImageStyle {
                max_width: Some(20.0),
                max_height: Some(20.0),
                ..ImageStyle::default()
            }))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
        )
    } else {
        Box::new(
            Align::new(TextBlock::new(
                "",
                TextBlockStyle {
                    font_size: appearance.text_scale().apply(FONT_SIZE_CONTROL),
                    color: appearance.text_color(),
                    wrap: false,
                    ..appearance.body_text_style()
                },
            ))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
        )
    };

    let target = MenuTarget::new(
        resolve(Label::SetSegmentIcon, language.get()),
        appearance.button_style(),
        source.clone(),
        &controls.popups,
    )
    .open_on_primary_click();
    let popup = Popup {
        handle: menu.handle.clone(),
        width: 210.0,
    };
    let cell = MenuCell::new(target, content, popup, move |_| {
        menu.prepare(index, &source, has_explicit_icon, language.get());
    });
    if has_explicit_icon {
        cell
    } else {
        cell.with_content_alpha(INHERITED_ICON_ALPHA)
    }
}
