//! Maps the semantic roles, properties and actions of LiveSplit controls to
//! UI Automation. The same values drive property queries and notifications.
use super::{array::Array, element::Element_Impl};
use accesskit::{
    Action, ActionData, AutoComplete, HasPopup, Invalid, Live, Orientation, Role, Toggled,
};
use accesskit_consumer::{FilterResult, NodeRef, common_filter};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL},
        System::{Com::SAFEARRAY, Variant::VARIANT},
        UI::Accessibility::{self as uia, *},
    },
    core::{BOOL, BSTR, Error, HRESULT, IUnknown, IUnknownImpl, PCWSTR, Result},
};

fn control_type(n: &NodeRef) -> UIA_CONTROLTYPE_ID {
    match n.role() {
        Role::Window | Role::Dialog => UIA_WindowControlTypeId,
        Role::Button | Role::ColorWell | Role::Switch => UIA_ButtonControlTypeId,
        Role::CheckBox | Role::MenuItemCheckBox => UIA_CheckBoxControlTypeId,
        Role::RadioButton | Role::MenuItemRadio => UIA_RadioButtonControlTypeId,
        Role::ComboBox | Role::EditableComboBox => UIA_ComboBoxControlTypeId,
        Role::Label | Role::Heading => UIA_TextControlTypeId,
        Role::Link => UIA_HyperlinkControlTypeId,
        Role::Image => UIA_ImageControlTypeId,
        Role::Document => UIA_DocumentControlTypeId,
        Role::ListBox => UIA_ListControlTypeId,
        Role::ListItem | Role::ListBoxOption => UIA_ListItemControlTypeId,
        Role::Menu => UIA_MenuControlTypeId,
        Role::MenuItem => UIA_MenuItemControlTypeId,
        Role::ProgressIndicator => UIA_ProgressBarControlTypeId,
        Role::Row | Role::RowHeader | Role::Cell => UIA_DataItemControlTypeId,
        Role::Table => UIA_TableControlTypeId,
        Role::TabList => UIA_TabControlTypeId,
        Role::Tab => UIA_TabItemControlTypeId,
        Role::TabPanel => UIA_PaneControlTypeId,
        Role::Slider => UIA_SliderControlTypeId,
        Role::Splitter => UIA_SeparatorControlTypeId,
        Role::Status => UIA_StatusBarControlTypeId,
        Role::Tooltip => UIA_ToolTipControlTypeId,
        Role::Group
        | Role::Form
        | Role::Main
        | Role::Region
        | Role::Paragraph
        | Role::RadioGroup => UIA_GroupControlTypeId,
        _ if n.is_text_input() => UIA_EditControlTypeId,
        _ => UIA_CustomControlTypeId,
    }
}

/// WAI-ARIA role tokens exposed by the controls and structured documents the
/// GUI publishes. UIA clients use these alongside the coarser control type.
fn aria_role(node: &NodeRef) -> Option<&'static str> {
    Some(match node.role() {
        Role::Button => "button",
        Role::Cell => "cell",
        Role::CheckBox => "checkbox",
        Role::ComboBox | Role::EditableComboBox => "combobox",
        Role::Dialog => "dialog",
        Role::Document => "document",
        Role::Form => "form",
        Role::Group => "group",
        Role::Heading => "heading",
        Role::Image => "img",
        Role::Link => "link",
        Role::ListBox => "listbox",
        Role::ListItem => "listitem",
        Role::ListBoxOption => "option",
        Role::Main => "main",
        Role::Menu => "menu",
        Role::MenuItem => "menuitem",
        Role::MenuItemRadio => "menuitemradio",
        Role::MenuItemCheckBox => "menuitemcheckbox",
        Role::Paragraph => "paragraph",
        Role::ProgressIndicator => "progressbar",
        Role::RadioButton => "radio",
        Role::RadioGroup => "radiogroup",
        Role::Region | Role::Window => "region",
        Role::Row => "row",
        Role::RowHeader => "rowheader",
        Role::Slider => "slider",
        Role::Splitter => "separator",
        Role::Status => "status",
        Role::Switch => "switch",
        Role::Tab => "tab",
        Role::Table => "table",
        Role::TabList => "tablist",
        Role::TabPanel => "tabpanel",
        Role::Tooltip => "tooltip",
        Role::ColorWell => "textbox",
        _ if node.is_text_input() => "textbox",
        _ => return None,
    })
}

fn aria_properties(node: &NodeRef) -> Option<String> {
    let mut properties = Vec::new();
    if let Some(popup) = node.has_popup() {
        properties.push(
            match popup {
                HasPopup::Menu => "haspopup=menu",
                HasPopup::Listbox => "haspopup=listbox",
                HasPopup::Tree => "haspopup=tree",
                HasPopup::Grid => "haspopup=grid",
                HasPopup::Dialog => "haspopup=dialog",
            }
            .to_owned(),
        );
    }
    if let Some(invalid) = node.data().invalid() {
        properties.push(
            match invalid {
                Invalid::True => "invalid=true",
                Invalid::Grammar => "invalid=grammar",
                Invalid::Spelling => "invalid=spelling",
            }
            .to_owned(),
        );
    }
    if let Some(complete) = node.data().auto_complete() {
        properties.push(
            match complete {
                AutoComplete::Inline => "autocomplete=inline",
                AutoComplete::List => "autocomplete=list",
                AutoComplete::Both => "autocomplete=both",
            }
            .to_owned(),
        );
    }
    if let Some(level) = node.level() {
        properties.push(format!("level={level}"));
    }
    if node.is_multiline() {
        properties.push("multiline=true".to_owned());
    }
    if node.is_busy() {
        properties.push("busy=true".to_owned());
    }
    if node.is_live_atomic() {
        properties.push("atomic=true".to_owned());
    }
    (!properties.is_empty()).then(|| properties.join(";"))
}

pub(crate) fn name(node: &NodeRef) -> Option<String> {
    if node.label_comes_from_value() {
        node.value()
    } else {
        node.label()
    }
}

fn landmark(node: &NodeRef) -> Option<UIA_LANDMARKTYPE_ID> {
    // Like Chromium, expose the built-in main landmark without a name.
    // Forms and regions become navigation stops only with an accessible
    // name, which may come from a labelled-by heading in this snapshot.
    match node.role() {
        Role::Main => Some(UIA_MainLandmarkTypeId),
        role @ (Role::Form | Role::Region) if name(node).is_some_and(|s| !s.trim().is_empty()) => {
            Some(if role == Role::Form {
                UIA_FormLandmarkTypeId
            } else {
                UIA_CustomLandmarkTypeId
            })
        }
        _ => None,
    }
}

pub(crate) fn selected(node: &NodeRef) -> Option<bool> {
    match node.role() {
        Role::MenuItemRadio | Role::RadioButton => node.toggled().map(|v| v == Toggled::True),
        _ => node.is_selected(),
    }
}

fn expanded(n: &NodeRef) -> ExpandCollapseState {
    match n.data().is_expanded() {
        Some(true) => ExpandCollapseState_Expanded,
        Some(false) => ExpandCollapseState_Collapsed,
        None => ExpandCollapseState_LeafNode,
    }
}

fn toggled(n: &NodeRef) -> ToggleState {
    match n.toggled() {
        Some(Toggled::True) => ToggleState_On,
        Some(Toggled::Mixed) => ToggleState_Indeterminate,
        _ => ToggleState_Off,
    }
}

fn value(n: &NodeRef) -> Option<String> {
    if n.supports_url() {
        n.url().map(str::to_owned)
    } else {
        n.value()
    }
}

#[derive(PartialEq)]
enum Value {
    Empty,
    Bool(bool),
    Int(i32),
    Number(f64),
    Text(String),
}

impl From<Value> for VARIANT {
    fn from(v: Value) -> Self {
        match v {
            Value::Empty => Self::default(),
            Value::Bool(v) => v.into(),
            Value::Int(v) => v.into(),
            Value::Number(v) => v.into(),
            Value::Text(v) => BSTR::from(v.as_str()).into(),
        }
    }
}

fn read_property(n: &NodeRef, p: UIA_PROPERTY_ID) -> Value {
    let optional = |v: Option<String>| v.map_or(Value::Empty, Value::Text);
    match p {
        uia::UIA_ControlTypePropertyId => Value::Int(control_type(n).0),
        uia::UIA_LocalizedControlTypePropertyId => {
            optional(n.role_description().map(str::to_owned))
        }
        uia::UIA_NamePropertyId => optional(name(n)),
        uia::UIA_LandmarkTypePropertyId => landmark(n).map_or(Value::Empty, |id| Value::Int(id.0)),
        uia::UIA_LocalizedLandmarkTypePropertyId
            if n.role() == Role::Region && landmark(n).is_some() =>
        {
            optional(n.role_description().map(str::to_owned))
        }
        uia::UIA_CulturePropertyId => n
            .language()
            .and_then(super::text_attributes::culture)
            .map_or(Value::Empty, Value::Int),
        uia::UIA_AriaRolePropertyId => optional(aria_role(n).map(str::to_owned)),
        uia::UIA_AriaPropertiesPropertyId => optional(aria_properties(n)),
        uia::UIA_FullDescriptionPropertyId => optional(n.description()),
        uia::UIA_HelpTextPropertyId => optional(n.placeholder().map(str::to_owned)),
        uia::UIA_AutomationIdPropertyId => {
            optional(n.html_id().or(n.author_id()).map(str::to_owned))
        }
        uia::UIA_ClassNamePropertyId => optional(n.class_name().map(str::to_owned)),
        uia::UIA_IsContentElementPropertyId | uia::UIA_IsControlElementPropertyId => {
            Value::Bool(common_filter(n) == FilterResult::Include)
        }
        uia::UIA_IsEnabledPropertyId => Value::Bool(!n.is_disabled()),
        uia::UIA_IsKeyboardFocusablePropertyId => Value::Bool(n.is_focusable(&common_filter)),
        uia::UIA_HasKeyboardFocusPropertyId => Value::Bool(n.is_focused()),
        uia::UIA_IsPasswordPropertyId => Value::Bool(n.is_password_input()),
        uia::UIA_IsDialogPropertyId => Value::Bool(n.is_dialog()),
        uia::UIA_IsRequiredForFormPropertyId => Value::Bool(n.is_required()),
        uia::UIA_OrientationPropertyId => Value::Int(
            match n.orientation() {
                Some(Orientation::Vertical) => OrientationType_Vertical,
                Some(Orientation::Horizontal) => OrientationType_Horizontal,
                None => OrientationType_None,
            }
            .0,
        ),
        uia::UIA_LiveSettingPropertyId => Value::Int(
            match n.live() {
                Live::Off => Off,
                Live::Polite => Polite,
                Live::Assertive => Assertive,
            }
            .0,
        ),
        uia::UIA_HeadingLevelPropertyId => Value::Int(super::text_attributes::heading_level(*n)),
        uia::UIA_LevelPropertyId => n
            .level()
            .and_then(|v| v.try_into().ok())
            .map_or(Value::Empty, Value::Int),
        uia::UIA_PositionInSetPropertyId => n
            .position_in_set()
            .and_then(|v| v.checked_add(1)?.try_into().ok())
            .map_or(Value::Empty, Value::Int),
        uia::UIA_SizeOfSetPropertyId => n
            .size_of_set_from_container(&common_filter)
            .and_then(|v| v.try_into().ok())
            .map_or(Value::Empty, Value::Int),
        uia::UIA_ValueValuePropertyId => optional(value(n)),
        uia::UIA_ValueIsReadOnlyPropertyId | uia::UIA_RangeValueIsReadOnlyPropertyId => {
            Value::Bool(n.is_read_only())
        }
        uia::UIA_RangeValueValuePropertyId => n.numeric_value().map_or(Value::Empty, Value::Number),
        uia::UIA_RangeValueMaximumPropertyId => {
            n.max_numeric_value().map_or(Value::Empty, Value::Number)
        }
        uia::UIA_RangeValueMinimumPropertyId => {
            n.min_numeric_value().map_or(Value::Empty, Value::Number)
        }
        uia::UIA_RangeValueSmallChangePropertyId => {
            n.numeric_value_step().map_or(Value::Empty, Value::Number)
        }
        uia::UIA_RangeValueLargeChangePropertyId => n
            .numeric_value_jump()
            .or(n.numeric_value_step())
            .map_or(Value::Empty, Value::Number),
        uia::UIA_ToggleToggleStatePropertyId => n
            .toggled()
            .map_or(Value::Empty, |_| Value::Int(toggled(n).0)),
        uia::UIA_ExpandCollapseExpandCollapseStatePropertyId => Value::Int(expanded(n).0),
        uia::UIA_SelectionItemIsSelectedPropertyId => selected(n).map_or(Value::Empty, Value::Bool),
        uia::UIA_SelectionCanSelectMultiplePropertyId => Value::Bool(n.is_multiselectable()),
        uia::UIA_SelectionIsSelectionRequiredPropertyId => Value::Bool(n.is_required()),
        uia::UIA_WindowIsModalPropertyId => Value::Bool(n.is_modal()),
        _ => Value::Empty,
    }
}

pub(crate) fn property(n: &NodeRef, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
    Ok(read_property(n, p).into())
}

pub(crate) fn changed_properties(
    old: &NodeRef,
    new: &NodeRef,
    mut changed: impl FnMut(UIA_PROPERTY_ID, VARIANT, VARIANT),
) {
    for id in [
        uia::UIA_ControlTypePropertyId,
        uia::UIA_LocalizedControlTypePropertyId,
        uia::UIA_NamePropertyId,
        uia::UIA_LandmarkTypePropertyId,
        uia::UIA_LocalizedLandmarkTypePropertyId,
        uia::UIA_CulturePropertyId,
        uia::UIA_AriaRolePropertyId,
        uia::UIA_AriaPropertiesPropertyId,
        uia::UIA_FullDescriptionPropertyId,
        uia::UIA_HelpTextPropertyId,
        uia::UIA_AutomationIdPropertyId,
        uia::UIA_ClassNamePropertyId,
        uia::UIA_IsContentElementPropertyId,
        uia::UIA_IsControlElementPropertyId,
        uia::UIA_IsEnabledPropertyId,
        uia::UIA_IsKeyboardFocusablePropertyId,
        uia::UIA_HasKeyboardFocusPropertyId,
        uia::UIA_IsPasswordPropertyId,
        uia::UIA_IsDialogPropertyId,
        uia::UIA_IsRequiredForFormPropertyId,
        uia::UIA_OrientationPropertyId,
        uia::UIA_LiveSettingPropertyId,
        uia::UIA_HeadingLevelPropertyId,
        uia::UIA_LevelPropertyId,
        uia::UIA_PositionInSetPropertyId,
        uia::UIA_SizeOfSetPropertyId,
        uia::UIA_ValueValuePropertyId,
        uia::UIA_ValueIsReadOnlyPropertyId,
        uia::UIA_RangeValueIsReadOnlyPropertyId,
        uia::UIA_RangeValueValuePropertyId,
        uia::UIA_RangeValueMaximumPropertyId,
        uia::UIA_RangeValueMinimumPropertyId,
        uia::UIA_RangeValueSmallChangePropertyId,
        uia::UIA_RangeValueLargeChangePropertyId,
        uia::UIA_ToggleToggleStatePropertyId,
        uia::UIA_ExpandCollapseExpandCollapseStatePropertyId,
        uia::UIA_SelectionItemIsSelectedPropertyId,
        uia::UIA_SelectionCanSelectMultiplePropertyId,
        uia::UIA_SelectionIsSelectionRequiredPropertyId,
        uia::UIA_WindowIsModalPropertyId,
    ] {
        let a = read_property(old, id);
        let b = read_property(new, id);
        if a != b {
            changed(id, a.into(), b.into());
        }
    }
}

impl Element_Impl {
    pub(crate) fn pattern(&self, n: NodeRef, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        macro_rules! interface {
            ($i:ty) => {
                Ok(self.to_interface::<$i>().into())
            };
        }
        match p {
            uia::UIA_InvokePatternId if n.is_invocable(&common_filter) => {
                interface!(IInvokeProvider)
            }
            uia::UIA_TogglePatternId if n.toggled().is_some() && selected(&n).is_none() => {
                interface!(IToggleProvider)
            }
            uia::UIA_ValuePatternId
                if n.supports_url() || (n.has_value() && !n.label_comes_from_value()) =>
            {
                interface!(IValueProvider)
            }
            uia::UIA_RangeValuePatternId if n.numeric_value().is_some() => {
                interface!(IRangeValueProvider)
            }
            uia::UIA_SelectionItemPatternId if selected(&n).is_some() => {
                interface!(ISelectionItemProvider)
            }
            uia::UIA_SelectionPatternId if n.is_container_with_selectable_children() => {
                interface!(ISelectionProvider)
            }
            uia::UIA_ScrollItemPatternId
                if n.supports_action(Action::ScrollIntoView, &common_filter) =>
            {
                interface!(IScrollItemProvider)
            }
            uia::UIA_ExpandCollapsePatternId if n.supports_expand_collapse() => {
                interface!(IExpandCollapseProvider)
            }
            uia::UIA_WindowPatternId if n.is_dialog() => interface!(IWindowProvider),
            uia::UIA_TextChildPatternId if super::text::text_container(n).is_some() => {
                interface!(ITextChildProvider)
            }
            uia::UIA_TextPatternId if n.supports_text_ranges() => interface!(ITextProvider),
            uia::UIA_TextEditPatternId
                if n.is_text_input() && !n.is_password_input() && n.supports_text_ranges() =>
            {
                interface!(super::text::TextEdit)
            }
            _ => Err(Error::empty()),
        }
    }

    fn set_selected(&self, on: bool) -> Result<()> {
        if self.read(|n, _, _| Ok(selected(&n)))? != Some(on) {
            self.action(Action::Click, None)?;
        }
        Ok(())
    }

    fn edit_value(&self, data: ActionData) -> Result<()> {
        if self.read(|n, _, _| Ok(n.is_read_only()))? {
            return Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into());
        }
        self.action(Action::SetValue, Some(data))
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.action(Action::Click, None)
    }
}

impl IScrollItemProvider_Impl for Element_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.action(Action::ScrollIntoView, None)
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.action(Action::Click, None)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.read(|n, _, _| Ok(toggled(&n)))
    }
}

impl IExpandCollapseProvider_Impl for Element_Impl {
    fn Expand(&self) -> Result<()> {
        self.action(Action::Expand, None)
    }

    fn Collapse(&self) -> Result<()> {
        self.action(Action::Collapse, None)
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        self.read(|n, _, _| Ok(expanded(&n)))
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn Value(&self) -> Result<BSTR> {
        self.read(|n, _, _| Ok(BSTR::from(value(&n).unwrap_or_default().as_str())))
    }

    fn SetValue(&self, text: &PCWSTR) -> Result<()> {
        if text.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: UIA lends a NUL-terminated UTF-16 string for this call.
        let text = unsafe { text.to_string() }.map_err(|_| E_INVALIDARG)?;
        self.edit_value(ActionData::Value(text.into()))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.read(|n, _, _| Ok(n.is_read_only().into()))
    }
}

impl IRangeValueProvider_Impl for Element_Impl {
    fn Value(&self) -> Result<f64> {
        self.read(|n, _, _| n.numeric_value().ok_or_else(|| E_INVALIDARG.into()))
    }

    fn SetValue(&self, v: f64) -> Result<()> {
        self.edit_value(ActionData::NumericValue(v))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        IValueProvider_Impl::IsReadOnly(self)
    }

    fn Minimum(&self) -> Result<f64> {
        self.read(|n, _, _| Ok(n.min_numeric_value().unwrap_or_default()))
    }

    fn Maximum(&self) -> Result<f64> {
        self.read(|n, _, _| Ok(n.max_numeric_value().unwrap_or_default()))
    }

    fn SmallChange(&self) -> Result<f64> {
        self.read(|n, _, _| Ok(n.numeric_value_step().unwrap_or_default()))
    }

    fn LargeChange(&self) -> Result<f64> {
        self.read(|n, _, _| {
            Ok(n.numeric_value_jump()
                .or(n.numeric_value_step())
                .unwrap_or_default())
        })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn IsSelected(&self) -> Result<BOOL> {
        self.read(|n, _, _| Ok(selected(&n).unwrap_or(false).into()))
    }

    fn Select(&self) -> Result<()> {
        self.set_selected(true)
    }

    fn AddToSelection(&self) -> Result<()> {
        self.set_selected(true)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.set_selected(false)
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.read(|n, _, ctx| {
            n.selection_container(&common_filter)
                .map(|p| ctx.element(p.id()).into_interface())
                .ok_or_else(Error::empty)
        })
    }
}

impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        self.read(|n, _, ctx| {
            let selected = n
                .items(&common_filter)
                .filter(|i| selected(i) == Some(true))
                .map(|i| ctx.element(i.id()).into_interface::<IUnknown>())
                .collect::<Vec<_>>();
            Ok(Array::interfaces(&selected)?.into_raw())
        })
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.read(|n, _, _| Ok(n.is_multiselectable().into()))
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        self.read(|n, _, _| Ok(n.is_required().into()))
    }
}

impl IWindowProvider_Impl for Element_Impl {
    fn SetVisualState(&self, _: WindowVisualState) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Close(&self) -> Result<()> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }

    fn WaitForInputIdle(&self, _: i32) -> Result<BOOL> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }

    fn CanMaximize(&self) -> Result<BOOL> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }

    fn CanMinimize(&self) -> Result<BOOL> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }

    fn IsModal(&self) -> Result<BOOL> {
        self.read(|n, _, _| Ok(n.is_modal().into()))
    }

    fn WindowVisualState(&self) -> Result<WindowVisualState> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }

    fn WindowInteractionState(&self) -> Result<WindowInteractionState> {
        Ok(WindowInteractionState_ReadyForUserInteraction)
    }

    fn IsTopmost(&self) -> Result<BOOL> {
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }
}
