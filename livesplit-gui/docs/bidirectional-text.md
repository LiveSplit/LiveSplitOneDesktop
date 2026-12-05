# Bidirectional text in LiveSplit One

LiveSplit follows Chromium for bidirectional selection on Windows and Linux. On macOS, editable fields and selectable Markdown use AppKit. This reference records the differences that matter when changing caret movement, selection, hit testing or paragraph layout. The Windows comparison includes WinUI 3's plain and rich text controls. Both use Rich Edit text services for ordinary arrow keys. [WinUI key dispatch](https://github.com/microsoft/microsoft-ui-xaml/blob/c3a31ef1024e3f3d33b4e6997badd5d1b7cf95ba/dxaml/xcp/core/native/text/Controls/TextBoxBase.cpp#L2399) · [Blink selection dispatch](https://chromium.googlesource.com/chromium/src/+/refs/tags/158.0.8127.38/third_party/blink/renderer/core/editing/selection_modifier.cc)

## Multiline fields across platforms

**Left and right below mean positions on the screen.** A rightward key can increase the offset in the string while moving the caret left on the screen. A collapsed selection has one caret. An extended selection keeps its anchor and moves its other end. Word-right means Ctrl+Right on Windows and Linux and Option+Right on macOS.

| Gesture or layout | LiveSplit Windows | Chrome Windows | Win32 EDIT / Rich Edit | WinUI 3 TextBox / RichEditBox | LiveSplit macOS / AppKit | Safari engine on macOS | Chrome macOS | LiveSplit Linux / Chromium Linux |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| English paragraph, then Hebrew paragraph, automatic or stock layout | Left, right | Left, right | Both left | Both left | Left, right | Left, right | Left, right | Left, right |
| Right inside Hebrew in an English paragraph | Left | Left | Left | Left | **Right** | **Right** | Left | Left |
| Shift+Right from that position | Extends left | Extends left | Extends left | Extends left | **Extends right** | Extends left | Extends left | Extends left |
| Right inside Latin in an RTL paragraph | Left | Left | Left | Left | **Right** | **Right** | Left | Left |
| Shift+Right inside that Latin run | Extends left | Extends left | Extends left | Extends left | **Extends right** | Extends left | Extends left | Extends left |
| Right to collapse a selection wholly inside Hebrew in an English paragraph | **Right edge** | **Right edge** | **Left edge** | **Left edge** | Right edge | Right edge | Right edge | Right edge |
| Word-right from inside the Hebrew word, followed by a space in an English paragraph | Next word start | Next word start | Next word start | Next word start | Current word end | Current word end | Current word end | Current word end |

The browser field uses `dir=auto` for the alignment row. An ordinary HTML textarea with inherited LTR direction gives a different reference. The AppKit column uses a multiline `NSTextView` with natural alignment and natural paragraph writing direction, as configured by LiveSplit. Native Windows controls use their stock alignment in the first row and an explicit paragraph direction for the movement rows. The Linux native-toolkit results are below.

## Windows controls and exact offsets

The following strings keep each visible character within one UTF-16 code unit. Offsets count from zero in **storage order**. In the first string, the selected Hebrew range `5…7` has its visual **right** edge at 5. In the second, the selected Latin range `5…7` has its visual right edge at 7.

| Fixture | Value | Direction |
| --- | --- | --- |
| H | `abc אבגדה def` | LTR |
| L | `אבג abcde דהו` | RTL |
| D | `אבג 12345 דהו` | RTL |
| E | `abc אבג def` | Explicit RTL, right-aligned for mouse input |
| M | `abc\nאבג\nxyz` | Automatic or stock direction |

| Starting position and input | LiveSplit / Chrome Windows | Win32 EDIT | Win32 Rich Edit | WinUI TextBox | WinUI RichEditBox |
| --- | --- | --- | --- | --- | --- |
| H at 6, Right | 7 | 7 | 7 | 7 | 7 |
| H at 6, Shift+Right | 6…7 | 6…7 | 6…7 | 6…7 | 6…7 |
| H selected 5…7, Right | **5** | **7** | **7** | **7** | **7** |
| L at 6, Right | 5 | 5 | 5 | 5 | 5 |
| L selected 5…7, Right | **7** | **5** | **5** | **5** | **5** |
| D at 6, Right | 5 | 5 | 5 | 5 | 5 |
| D selected 5…7, Right | **7** | **5** | **5** | **5** | **5** |
| H at 6, Ctrl+Right | 10 | 10 | 10 | 10 | 10 |
| H at 6, Ctrl+Delete | Deletes to the start of the next word, including the space | Same | Same | Same | Same |
| L at 6, Ctrl+Right | 4 | 4 | 4 | 4 | 4 |
| L at 6, Home / End (unwrapped) | 0 / 13 | 0 / 13 | 0 / 13 | 0 / 13 | 0 / 13 |
| M at the end of `abc`, hold Right | Alternates between that line end and the next line start | Reaches text end | Reaches text end | Reaches text end | Reaches text end |
| M from the same caret, hold Shift+Right | Extends through all visible text | Through text end | Can include final paragraph mark | Through text end | Can include final paragraph mark |
| E, click empty space well left of the text | 11 | 11 | 11 | **8** | 11 |
| E, press Left immediately after that click | Stays at 11 | Stays at 11 | Stays at 11 | **Moves to 9** | Stays at 11 |
| E, set the caret directly to 11, then press Right | 10 | 10 | 10 | 10 | 10 |

The last three rows distinguish a pointer difference from a keyboard difference. On WinUI 3, seeding both controls at offset 11 gives identical Right movement. Clicking the same empty space gives them different starting offsets. The rich control can also expose one extra endpoint when extending beyond the final visible character. For M, its selection reached 12 with 11 visible-text units including breaks. Classic EDIT counts each CRLF as two units. The table compares corresponding visible positions across that encoding difference.

### Alignment and drag selection

WinUI exposes separate `TextReadingOrder` and `TextAlignment` properties. Both reported `DetectFromContent` in the stock controls. To test what that actually places on screen, populate a **fresh** control with the entire value. Compare against explicit left and right alignment and measure the first character on each line. These results concern loading plain text. Rich-text paragraph formatting and interactive changes of input language have their own effects. [TextReadingOrder](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.controls.textbox.textreadingorder) · [TextAlignment](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.textalignment)

| Three lines in one value | LiveSplit / Chrome with automatic direction | Classic EDIT, stock | WinUI TextBox, stock | WinUI RichEditBox, stock plain-text document |
| --- | --- | --- | --- | --- |
| English, Hebrew with digits, digits only | Left, right, left | Left, left, left | Left, left, left | Left, left, left |
| Hebrew with digits, English, digits only | Right, left, left | Left, left, left | **Right, right, right** | **Left, left, left** |

For a comparable drag in E, press inside the Latin run at a point that gives caret **2** in each control. Drag left across all three runs and release in the empty area well beyond the leftmost glyph, still inside the field. Read back the selection after release.

| Windows control | Selected range after the drag |
| --- | --- |
| Chrome textarea | `2…11`, through the end of the string |
| WinUI TextBox | `2…8`, up to the start of the final Latin word in storage order |
| WinUI RichEditBox | `2…12`, including the final paragraph mark |

The initial caret and the release point both matter. Releasing near the last painted glyph can give a different endpoint from releasing farther into the empty area. LiveSplit also tests dragging across a directional boundary and reversing back to the original anchor. [Blink pointer selection](https://chromium.googlesource.com/chromium/src/+/refs/tags/158.0.8127.38/third_party/blink/renderer/core/editing/bidi_adjustment.cc) · [LiveSplit pointer tests](../src/text/paragraph/pointer.rs)

## macOS editable fields

The MacBook comparison used the same UTF-16 fixtures as Windows. It sent editing selectors to a TextKit 2 `NSTextView` configured like LiveSplit's native editor and the corresponding macOS edit commands to a Chrome textarea. For Safari's engine, an offscreen `WKWebView` hosted the textarea. Its window received AppKit key events and the page verified the trusted keydown, key name and modifiers before reading the selection. This exercises the system WebKit shipped with Safari 27.2 (build 22625.2.8.11.9). Safari app automation was off. The explicit-RTL test sets the initial caret programmatically to isolate the first keypress from mouse hit testing.

| Starting position and input | AppKit NSTextView | Safari engine (WKWebView) | Chrome macOS, default |
| --- | --- | --- | --- |
| H at 6, Right / Left | 5 / 7 | 5 / 7 | 7 / 5 |
| H at 6, Shift+Right | 5…6 | 6…7 | 6…7 |
| H selected 5…7, Right | 5 (visual right edge) | 5 | 5 |
| L or D at 6, Right / Left | 7 / 5 | 7 / 5 | 5 / 7 |
| L or D at 6, Shift+Right | 6…7 | 5…6 | 5…6 |
| L or D selected 5…7, Right | 7 (visual right edge) | 7 | 7 |
| H at 6, Option+Right / forward word delete | 9 / leaves the following space | Same | Same |
| E at 11, Right / Shift+Right | **9** / **9…11** | **9** / **10…11** | **10** / **10…11** |
| E at 11, Left | Stays at 11 | Stays at 11 | Stays at 11 |
| M at 3, repeated Right | Alternates 4, 3 | 4, 6, 5, 7, 8, 9, 10, 11, then stays | Alternates 4, 3 |
| M at 3, repeated Shift+Right | Extends one unit at a time through 11 | Same | Same |
| Lines aligned automatically, English / Hebrew with digits / digits only | Left, right, left | Left, right, left | Left, right, left |
| Same lines with Hebrew first, then English, then digits | Right, left, left | Right, left, left | Right, left, left |

WebKit handles a plain Right by asking for the next visible position to the right. Shift+Right takes a separate path that extends the selection in storage order according to the enclosing block's direction. A single visual step and a contiguous range in storage order can agree inside a run and diverge at its boundary. AppKit also supports multiple selected ranges. Preserve the native editor as the macOS reference for editable fields, and distinguish moving, extending and collapsing when comparing read-only content. [WebKit selection code](https://github.com/WebKit/WebKit/blob/main/Source/WebCore/editing/FrameSelection.cpp) · [WebKit discussion of selection direction](https://bugs.webkit.org/show_bug.cgi?id=24303)

The read-only native reference uses a selectable, noneditable TextKit 2 `NSTextView`. In H at 6, Right landed at 5 and Shift+Right selected `5…6`, just as in the editable view. From 0, five Shift+Right commands produced two simultaneous ranges, `0…4` and `8…9`. Together they cover the visual prefix: the Latin word, its following space and the visually adjacent Hebrew letter. Treating the outer endpoints as one interval would also copy the intervening Hebrew letters. [AppKit selected ranges](https://developer.apple.com/documentation/appkit/nstextview/selectedranges) · [LiveSplit’s native read-only document](../src/platform/os/macos/document/view.m)

### macOS selectable Markdown

List and quote indentation follows the paragraph’s reading direction. Section margins stay on the left and apply to whole table rows. List markers hang outside the text column, so the first word, wrapped lines, and authored hard breaks align. A marker wider than the usual gutter expands that item’s column enough to display the number.

In the preview's first paragraph, `abc אבג def`, start at the left edge of the `a` and drag right through the first Hebrew glyph reached on screen (`ג`). The visible highlight is continuous across the direction change. Two half-open UTF-16 ranges identify its characters in storage order.

| Gesture | Stock read-only NSTextView | LiveSplit Markdown | Plain text copied by both |
| --- | --- | --- | --- |
| Mouse drag across that boundary | `0…4` and `6…7` | `0…4` and `6…7` | `abc ג` |
| Five Shift+Right presses from offset 0 | `0…4` and `6…7` | `0…4` and `6…7` | `abc ג` |

The regression test sends the drag samples through AppKit and reads the native selection into a private pasteboard. Both editable fields and selectable Markdown leave mouse tracking, arrow movement, and copying to the active `NSTextView`. When an editable field hands its value back to LiveSplit, it includes the additional selected ranges so that presenting the field again preserves the selection. The portable arrow implementation serves Windows and Linux. [AppKit document fixture](../tests/appkit/document.m) · [Native field handoff](../src/text/editor/body.rs) · [Portable arrow movement](../src/text/paragraph/horizontal.rs)

The layout engine also matters for read-only Markdown. On macOS 27.2.1, I compared drags from the preceding paragraph into the middle of `split` in `שלום עולם — split 2 of 3.`.

| Document and control | Settled layout engine | Highlight on the target line |
| --- | --- | --- |
| Full Markdown feature sample, LiveSplit and an unmodified `NSTextView` with the same attributed content | TextKit 1 | Two separated pieces. Both controls select and copy the same characters in storage order. |
| Same stock view with only the native table formatting removed, or only the horizontal rule formatting removed | TextKit 1 | Two separated pieces in either case. |
| Same stock view with both kinds of text block removed, keeping the text and all other attributes | TextKit 2 | One continuous highlight, represented by two ranges in storage. |

The table and horizontal rule each use paragraph text blocks, which cause AppKit to switch the whole view to compatibility layout asynchronously. Allow the main run loop to process the switch before recording results. Starting in Hebrew on the same line or dragging up from the next paragraph produced the same distinction. Apple calls the visually continuous behavior *Natural Selection*. [Apple’s explanation of Natural Selection](https://developer.apple.com/videos/play/wwdc2025/222/?time=755)

### Why stock Chromium differs

Blink previously used visual arrow movement. Chrome 76 deliberately changed it when LayoutNG replaced the inline boxes that the old algorithm depended on. The announcement cites recurring bugs and maintenance cost, identifies Windows and Android precedents, and explicitly acknowledges the divergence from macOS. In 2026 a Chromium proposal revisited visual movement. Its author reports that Arabic–English bilingual participants strongly expected arrows to move in screen direction. The public explainer gives neither the sample size nor a macOS breakdown. [Original Blink decision and discussion](https://groups.google.com/a/chromium.org/g/blink-dev/c/Rm1CGy6RBAI/m/uYN8IiZlCgAJ) · [Intent to prototype](https://groups.google.com/a/chromium.org/g/blink-dev/c/GIg4Ll81BxQ) · [User research summary and proposal](https://github.com/MicrosoftEdge/MSEdgeExplainers/blob/main/Editing/bidi-visual-order-caret-movement-explainer.md)

On the same Mac, Chrome 158.0.8127.91 with both `BidiCaretAffinity` and `BidiVisualOrderCaretMovement` enabled moved Right to 5 in H and 7 in L and D, matching AppKit and WebKit. Shift+Right also matched AppKit for those three single steps. Other cases still differed. Option+Right in H landed at 4 instead of 9, and repeated Right from 3 in M stayed at 3. Use a disposable profile for the experiment and the stock configuration for the Chrome columns. [Blink flag dependency](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/platform/runtime_enabled_features.json5) · [Chromium tracking issue](https://issues.chromium.org/issues/499819853)

## Linux toolkits and browsers

These are default **multiline** controls on Manjaro. GtkTextView, QTextEdit and browser textareas were given the same strings and starting selections. KDE applications can choose a different Qt cursor policy or implement their own editor. The Qt column specifically describes Qt Widgets. [GTK TextView](https://github.com/GNOME/gtk/blob/4.20.3/gtk/gtktextview.c) · [Qt cursor movement policy](https://doc.qt.io/qt-6/qtextdocument.html#defaultCursorMoveStyle) · [Firefox bidi caret preference](https://searchfox.org/firefox-main/search?q=bidi.edit.caret_movement_style)

| Gesture | GTK 4 | Firefox | Chromium / LiveSplit | Qt 6 |
| --- | --- | --- | --- | --- |
| H, Right inside Hebrew | Visually right | Visually right | Visually left | Visually left |
| H, Shift+Right | Extends right | Extends left | Extends left | Extends left |
| L or D, Right inside Latin or digits | Visually right | Visually right | Visually left | Visually left |
| L, Shift+Right inside Latin | Extends right | Extends right | Extends left | Extends left |
| H selected 5…7, Right | 7 (left edge) | 5 (right edge) | 5 (right edge) | 7 (left edge) |
| Same gesture in the **single-line** control | **5** | 5 | 5 | 7 |
| H at 6, Ctrl+Right | 9, word end | 9, word end | 9, word end | 10, next word start |
| H at 6, Ctrl+Delete | Keeps following space | Keeps following space | Keeps following space | Deletes following space |
| In `abc אבג def` at 4, Right with US → Hebrew keyboard layout | Destination changes from 6 to 8 | 6 in both | 5 in both | 5 in both |

GTK's split-cursor option gave 6 with either keyboard layout on that boundary. Qt's visual-movement option changed the plain Right inside H to visually right. The default X11 comparison and a subset repeated on Wayland establish the behavior of these controls and configurations. Electron applications using ordinary Chromium text controls inherit the Blink behavior. A custom editor can implement its own movement.

The following additional **Right** destinations use Unicode **code-point** offsets, as in the Linux probes. This unit matters for the emoji example. The Chromium column here records browser measurements.

| Text or boundary | Start | GTK | Firefox | Chromium | Qt |
| --- | ---: | ---: | ---: | ---: | ---: |
| Arabic letters in LTR `abc مرحبا def` | 6 | 5 | 5 | 7 | 7 |
| Arabic-Indic digits in RTL `عرب ١٢٣٤٥ نص` | 6 | 7 | 7 | 5 | 5 |
| Parentheses in RTL `אבג (abc) דהו` | 4 | 3 | 3 | 3 | 3 |
| Hebrew with combining marks in LTR `a שָׁב z` | 2 | 5 | 7 | 5 | 5 |
| Joined emoji in LTR `a 👩‍💻 ב` | 2 | 5 | 5 | 5 | 5 |
| Before Hebrew inside RLI…PDI in LTR `abc [RLI]אבג[PDI] def` | 4 | 7 | 5 | 5 | 5 |
| Automatic direction, leading RLM in `[RLM]abc אבג def` | 2 | 3 | 3 | 1 | 1 |
| Nested isolates in LTR `ab [RLI]אב [LRI]cd[PDI] ג[PDI] z` | 8 | 9 | 9 | 9 | 9 |

Each bracketed name stands for one invisible code point. RLM is a right-to-left mark, RLI and LRI open directional isolates, and PDI closes an isolate.

## Field, document and renderer boundaries

| Case | Current LiveSplit behavior and reference |
| --- | --- |
| Plain Right versus Shift+Right across differently directed lines | Blink uses the caret's line direction for a plain arrow and the enclosing block's direction for extending a field selection. This is why the two gestures have different outcomes in M. [Horizontal navigation and regression cases](../src/text/paragraph/horizontal.rs) |
| Selectable Markdown paragraphs | On Windows and Linux each paragraph is its own block. Between an English paragraph and a Hebrew paragraph, repeated Shift+Right can revisit the boundary in Chrome caret browsing and in LiveSplit. The same text in one multiline field can be selected to the end. [Markdown navigation tests](../src/widgets/content/markdown/selection/tests.rs) |
| Hard break versus soft wrap | At a soft wrap the same stored offset can draw at two different line edges. Home, End, vertical movement and pointer tests need the rendered line and caret affinity. Editable fields retain wrap whitespace. Read-only text can collapse it. [Paragraph geometry](../src/text/paragraph/mod.rs) |
| Pasted Unicode separators | Windows and Linux preserve U+2028 and U+2029 in the value while rendering them inline. U+2029 can start a differently directed Unicode paragraph on the same physical line. LF starts a new physical line. [Renderer regression cases](../src/text/editor/render/geometry_tests.rs) |
| RTL hard breaks in the Skia renderer | The pinned SkParagraph can shift hit positions and range boxes on an RTL line ending in a hard break. This affects vertical movement in the optional Windows Skia renderer. Recheck when the Rust bindings include the upstream fix. [Skia fix](https://github.com/google/skia/commit/c81da582c257fec9279f9b7d3cf9f440af940f1f) |

## Reproducing and updating the comparison

The Windows measurements used OS build 26300, classic multiline `EDIT`, `msftedit!RICHEDIT50W`, Windows App SDK packages 1.8.260317003 and 2.7.0, and Chrome 158.0.8127.38. The two WinUI SDK versions agreed on every recorded keyboard and alignment case. The matched-start drag checks used SDK 2.7.0. The macOS measurements used macOS 27.2.1, TextKit 2, the system WebKit from Safari 27.2 and Chrome 158.0.8127.88 and .91. The WebKit alignment check measured the horizontal bounds of painted text on each line of a textarea snapshot. The Manjaro measurements used GTK 4.20.3, Qt Widgets 6.10.1, Firefox 161 and Chromium 158.0.8127.88.

1. Run `cargo run --locked -p livesplit-gui --example bidirectional_text`. For browsers, compare a textarea with editable fields and individual `<p dir="auto">` elements with selectable Markdown. Enable caret browsing for plain arrows in a browser document.
2. Set the exact fixture, base direction and selection before each gesture. For WinUI movement, use `AcceptsReturn`, the chosen `FlowDirection` and `TextReadingOrder.UseFlowDirection`. For the alignment rows, leave both properties at their defaults and also try explicit left and right alignment. For classic EDIT use `WS_EX_RTLREADING` and right alignment for the explicit RTL case. For Rich Edit set the paragraph's RTL effect.
3. Give the control focus, send the physical key and read the selection. WinUI TextBox exposes `SelectionStart` and `SelectionLength`. RichEditBox exposes `Document.Selection.StartPosition` and `EndPosition`. Check caret geometry when a row describes physical movement. For clicks, test the empty area and the glyph separately. For drags, record the initial caret as well as the range after mouse-up.
4. When a behavior changes, update the affected platform and control cells and the corresponding LiveSplit regression. Keep the fixture, offset unit, control class, rendering backend and framework version alongside any new exception. [LiveSplit editing convention](../src/text/paragraph/horizontal.rs) · [Windows word policy](../src/text/words/platform_policy/windows.rs) · [AppKit text editor](../src/platform/os/macos/text_editor/mod.rs)
