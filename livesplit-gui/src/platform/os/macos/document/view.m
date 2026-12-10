// One AppKit text system owns the whole read-only document. The Rust host
// supplies parsed spans and already-decoded images; this view never reads a
// URL. TextKit owns all glyph positions, mouse tracking and selected ranges.
#import <AppKit/AppKit.h>
#import <CoreText/CoreText.h>
#import <Carbon/Carbon.h> // Virtual key constants, independent of the keyboard layout.

static NSAttributedStringKey const LSOLinkIndex = @"LiveSplitDocumentLink";

// For faces supplied only in regular weight, keep the same glyphs and metrics
// as the surrounding prose. Stroke width is a percentage of the point size;
// a negative value asks AppKit to fill as well as stroke the glyph. At body
// size, 6.5% approximates the ink coverage of Fira Sans Bold on both light
// and dark backgrounds. The shear moves the top of an upright glyph a
// quarter of its height to the right.
static const CGFloat LSOBoldStrokePercent = -6.5;
static const CGFloat LSOItalicShear = 0.25;

// AccessKit supplies all accessibility children of winit's rendering view.
// Publish this single native child alongside that tree. Its actual text view
// stays below overlay scrollbars for drawing and physical pointer hits.
@interface LSOReadingOrder : NSView
@property(weak) NSTextView *text;
@end
@implementation LSOReadingOrder
- (NSView *)hitTest:(NSPoint)point { return nil; }
- (NSArray *)accessibilityChildren { return self.text ? @[self.text] : @[]; }
- (id)accessibilityHitTest:(NSPoint)screenPoint {
    NSPoint local = [self convertPoint:[self.window convertPointFromScreen:screenPoint] fromView:nil];
    if (!NSPointInRect(local,self.bounds)) return nil;
    return [self.text accessibilityHitTest:screenPoint];
}
@end

@protocol LSODocumentActions <NSTextViewDelegate>
- (BOOL)handleLinkReturn:(BOOL)repeat;
@end

@interface LSODocumentText : NSTextView
@property(weak) NSView *inputHost;
@property(weak) NSView *readingOrder;
@property(strong) NSNumber *keyboardLink;
@property(strong) NSMutableIndexSet *hostKeys;
@property(strong) NSTrackingArea *linkTracking;
@property(nonatomic) NSRange hoveredLink;
@property NSRect requestedReveal;
@property BOOL revealAfterKey;
@end
@implementation LSODocumentText
- (void)setHoveredLink:(NSRange)range {
    if (NSEqualRanges(_hoveredLink, range)) return;
    NSRange previous = _hoveredLink;
    _hoveredLink = range;
    // Both text engines honor the attributed string here. TextKit 2 can
    // ignore temporary rendering attributes when applying its link style.
    NSTextStorage *storage = self.textStorage;
    [storage beginEditing];
    if (previous.length) [storage removeAttribute:NSUnderlineStyleAttributeName range:previous];
    if (range.length) [storage addAttribute:NSUnderlineStyleAttributeName value:@(NSUnderlineStyleSingle) range:range];
    [storage endEditing];
}

- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)board types:(NSArray<NSPasteboardType> *)types {
    // AppKit serializes the displayed attributes when copying or dragging
    // rich text. Only the document's own formatting belongs on the pasteboard.
    NSRange hover = _hoveredLink;
    self.hoveredLink = NSMakeRange(0, 0);
    BOOL written = [super writeSelectionToPasteboard:board types:types];
    self.hoveredLink = hover;
    return written;
}

- (NSRange)linkAtWindowPoint:(NSPoint)point {
    NSRange none = NSMakeRange(0, 0);
    if (!self.window || !NSPointInRect([self convertPoint:point fromView:nil], self.visibleRect)) return none;
    NSPoint screen = [self.window convertPointToScreen:point];
    NSUInteger index = [self characterIndexForPoint:screen];
    if (index >= self.string.length || ![self.textStorage attribute:LSOLinkIndex atIndex:index effectiveRange:NULL]) return none;

    // TextKit returns the nearest character even in empty line space.
    // Require a hit inside the actual glyph cluster before decorating it.
    NSRange glyph = [self.string rangeOfComposedCharacterSequenceAtIndex:index];
    if (!NSPointInRect(screen, [self firstRectForCharacterRange:glyph actualRange:NULL])) return none;
    if (NSLocationInRange(index, _hoveredLink)) return _hoveredLink;

    // Emphasis can split a link into several attribute runs. The stable link
    // index spans them all and distinguishes neighboring links to the same URL.
    NSRange span;
    [self.textStorage attribute:LSOLinkIndex atIndex:index longestEffectiveRange:&span inRange:NSMakeRange(0, self.string.length)];
    return span;
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (!self.linkTracking) {
        self.linkTracking = [[NSTrackingArea alloc] initWithRect:NSZeroRect options:NSTrackingInVisibleRect |
            NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInKeyWindow owner:self userInfo:nil];
        [self addTrackingArea:self.linkTracking];
    }
    // The host can scroll the document underneath a stationary pointer.
    if (self.window.isKeyWindow) self.hoveredLink = [self linkAtWindowPoint:self.window.mouseLocationOutsideOfEventStream];
}

- (void)mouseMoved:(NSEvent *)event {
    [super mouseMoved:event];
    self.hoveredLink = [self linkAtWindowPoint:event.locationInWindow];
}

- (void)mouseEntered:(NSEvent *)event {
    [super mouseEntered:event];
    if (event.trackingArea == self.linkTracking) self.hoveredLink = [self linkAtWindowPoint:event.locationInWindow];
}

- (void)mouseExited:(NSEvent *)event {
    [super mouseExited:event];
    if (event.trackingArea == self.linkTracking) self.hoveredLink = NSMakeRange(0, 0);
}

- (void)viewWillMoveToWindow:(NSWindow *)window {
    if (!window) self.hoveredLink = NSMakeRange(0, 0);
    [super viewWillMoveToWindow:window];
}

- (id)accessibilityParent {
    NSView *container = self.readingOrder.superview;
    return container ? NSAccessibilityUnignoredAncestor(container) : [super accessibilityParent];
}
- (void)mouseDown:(NSEvent *)event {
    self.keyboardLink = nil;
    NSView *host = self.inputHost;
    [host mouseDown:event];
    if (self.window) [super mouseDown:event];
    // NSTextView tracks the whole drag synchronously, including its release.
    // Balance the host press so the retained window never keeps a button down.
    NSEvent *up = [NSEvent mouseEventWithType:NSEventTypeLeftMouseUp
        location:host.window.mouseLocationOutsideOfEventStream modifierFlags:NSEvent.modifierFlags
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:event.windowNumber context:nil
        eventNumber:event.eventNumber clickCount:event.clickCount pressure:0];
    if (up) [host mouseUp:up];
}
- (void)scrollWheel:(NSEvent *)event {
    // The existing retained viewport owns scrolling for the whole dialog.
    [self.inputHost scrollWheel:event];
}
- (void)keyDown:(NSEvent *)event {
    // A native responder can retain focus through a Tab (e.g. from link
    // to link). Deliver both halves of a host command to the same owner.
    NSUInteger key = event.keyCode;
    [self.hostKeys removeIndex:key];
    BOOL enter = key == kVK_Return || key == kVK_ANSI_KeypadEnter;
    if (enter && [(id<LSODocumentActions>)self.delegate handleLinkReturn:event.isARepeat]) return;
    if (self.inputHost && (key == kVK_Tab || key == kVK_Escape || enter)) {
        if (!self.hostKeys) self.hostKeys = [NSMutableIndexSet new];
        [self.hostKeys addIndex:key];
        [self.inputHost keyDown:event];
        return;
    }
    self.keyboardLink = nil;
    self.revealAfterKey = YES;
    [super keyDown:event];
    self.revealAfterKey = NO;
}
- (void)keyUp:(NSEvent *)event {
    if ([self.hostKeys containsIndex:event.keyCode]) {
        [self.hostKeys removeIndex:event.keyCode];
        [self.inputHost keyUp:event];
    } else if (event.keyCode != kVK_Return && event.keyCode != kVK_ANSI_KeypadEnter) {
        // A link activation consumes Return locally, including its release.
        [super keyUp:event];
    }
}
- (void)scrollRangeToVisible:(NSRange)range {
    [super scrollRangeToVisible:range];
    if (!self.revealAfterKey || !self.window || NSMaxRange(range) > self.string.length) return;
    NSRect screen = [self firstRectForCharacterRange:range actualRange:NULL];
    self.requestedReveal = [self convertRect:[self.window convertRectFromScreen:screen] fromView:nil];
}
@end

// Missing pictures keep an object position too. Replacing a thumbnail after
// a download must never change the indices of an active native selection.
@interface LSOPicture : NSTextAttachmentCell
@property(copy) NSString *alternative;
@property(strong) NSDictionary *attributes;
@property NSSize displaySize;
@end
@implementation LSOPicture
- (NSString *)accessibilityLabel { return self.alternative; }
- (NSSize)cellSize { return self.displaySize; }
- (void)drawWithFrame:(NSRect)frame inView:(NSView *)view {
    if (self.image) {
        [self.image drawInRect:frame fromRect:NSZeroRect operation:NSCompositingOperationSourceOver
                      fraction:1 respectFlipped:YES hints:nil];
    } else {
        [self.alternative drawInRect:frame withAttributes:self.attributes];
    }
}
@end

@interface LSODocument : NSView <LSODocumentActions>
@property(strong) LSODocumentText *text;
@property(strong) LSOReadingOrder *readingOrder;
@property(strong) NSFont *bodyFont;
@property(strong) NSColor *foreground, *codeBackground, *border;
@property(strong) NSMutableArray<LSOPicture *> *pictures;
@property(strong) NSMutableArray<NSValue *> *pictureRanges, *links;
@property(strong) NSMutableParagraphStyle *paragraph;
@property(strong) NSTextTable *table;
@property CGFloat size, spacing, maxImageHeight, lastWidth, measuredHeight;
@property CGFloat blockPadding, ruleThickness, sectionLeft;
@property NSUInteger paragraphStart;
@property BOOL bold, code;
@property(copy) void (^activateLink)(NSUInteger);
@property(copy) void (^documentChanged)(void);
@property(copy) NSString *openLabel, *addressLabel, *selectionCopyLabel, *selectAllLabel;
@property(strong) NSImage *openIcon, *addressIcon;
@property BOOL hasSelection;
@end

@implementation LSODocument
- (BOOL)isFlipped { return YES; }
- (void)setInputHost:(NSView *)host { self.text.inputHost = host; }
- (BOOL)documentFocused { return self.window && self.window.firstResponder == self.text; }
- (NSRect)takeReveal {
    NSRect rect = self.text.requestedReveal;
    self.text.requestedReveal = NSZeroRect;
    return rect;
}
- (void)releaseDocumentFocus {
    if (self.documentFocused) [self.window makeFirstResponder:self.text.inputHost];
    self.text.keyboardLink = nil;
}
- (void)detachFromHost {
    // Removing the first responder directly can leave NSWindow handling
    // the next keyboard event. Restore the rendering view before detaching.
    [self releaseDocumentFocus];
    [self.readingOrder removeFromSuperview];
    [self removeFromSuperview];
    self.text.inputHost = nil;
    [self.text.hostKeys removeAllIndexes];
}
- (void)appendDivider {
    // A paragraph border stretches with the text container and remains decoration
    // when the user copies a selection across the thematic break.
    NSTextBlock *line = [NSTextBlock new];
    // An empty paragraph has no intrinsic content width. Give its border
    // the available width explicitly, including after a window resize.
    [line setWidth:self.sectionLeft type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockMargin edge:NSMinXEdge];
    self.paragraph.headIndent = self.paragraph.firstLineHeadIndent = self.paragraph.tailIndent = 0;
    [line setContentWidth:100 type:NSTextBlockPercentageValueType];
    [line setWidth:self.ruleThickness type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockBorder edge:NSMinYEdge];
    [line setBorderColor:self.border forEdge:NSMinYEdge];
    self.paragraph.maximumLineHeight = self.ruleThickness;
    self.paragraph.textBlocks = @[line];
}
- (void)textViewDidChangeSelection:(NSNotification *)note {
    if (self.text.keyboardLink && ![self hasKeyboardLinkSelection]) self.text.keyboardLink = nil;
    self.hasSelection = NO;
    for (NSValue *value in self.text.selectedRanges) {
        if (value.rangeValue.length) {
            self.hasSelection = YES;
            break;
        }
    }
    if (self.documentChanged) self.documentChanged();
}
- (void)layoutManagerChanged:(NSNotification *)note {
    // AppKit may switch engines on the next run-loop turn after installing
    // a table or rule. Its old height can then clip a trailing row or leave
    // blank scrollable space, even though the document width never changed.
    if (self.lastWidth < 0) return;
    self.lastWidth = -1;
    if (self.documentChanged) self.documentChanged();
}
// Decode catalog artwork once per document. The template supplies coverage
// and AppKit chooses its ink for light, dark and highlighted menu rows.
static NSImage *linkMenuIcon(NSData *data) {
    if (!data) return nil;
    NSImage *image = [[NSImage alloc] initWithData:data];
    image.size = NSMakeSize(16, 16); // Standard AppKit menu artwork, in points.
    image.template = YES;
    return image;
}

- (void)setOpenLabel:(NSString *)open address:(NSString *)address copy:(NSString *)copy selectAll:(NSString *)selectAll
            openIcon:(NSData *)openIcon addressIcon:(NSData *)addressIcon {
    self.openLabel = open;
    self.addressLabel = address;
    self.selectionCopyLabel = copy;
    self.selectAllLabel = selectAll;
    self.openIcon = linkMenuIcon(openIcon);
    self.addressIcon = linkMenuIcon(addressIcon);
}
- (NSMenu *)textView:(NSTextView *)view menu:(NSMenu *)menu forEvent:(NSEvent *)event atIndex:(NSUInteger)index {
    if (index >= view.textStorage.length) return menu;
    NSURL *url = [view.textStorage attribute:NSLinkAttributeName atIndex:index effectiveRange:NULL];
    if (!url) return menu;
    // Asking AppKit to open a URL directly would bypass the caller's link
    // action. The index and URL belong to this particular menu opening.
    NSMenu *links = [NSMenu new];
    NSMenuItem *open = [links addItemWithTitle:self.openLabel action:@selector(openMenuLink:) keyEquivalent:@""];
    open.target = self;
    open.image = self.openIcon;
    open.representedObject = [view.textStorage attribute:LSOLinkIndex atIndex:index effectiveRange:NULL];
    NSMenuItem *address = [links addItemWithTitle:self.addressLabel action:@selector(putMenuAddressOnPasteboard:) keyEquivalent:@""];
    address.target = self;
    address.image = self.addressIcon;
    address.representedObject = url;
    [links addItem:NSMenuItem.separatorItem];
    [links addItemWithTitle:self.selectionCopyLabel action:@selector(copy:) keyEquivalent:@""].target = view;
    [links addItemWithTitle:self.selectAllLabel action:@selector(selectAll:) keyEquivalent:@""].target = view;
    return links;
}
- (void)openMenuLink:(NSMenuItem *)item {
    if (self.activateLink) self.activateLink([item.representedObject unsignedIntegerValue]);
}
- (void)putMenuAddressOnPasteboard:(NSMenuItem *)item {
    NSURL *url = item.representedObject;
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    [board clearContents];
    [board setString:url.absoluteString forType:NSPasteboardTypeString];
}
- (BOOL)textView:(NSTextView *)view clickedOnLink:(id)link atIndex:(NSUInteger)index {
    if (index < view.textStorage.length) {
        NSNumber *number = [view.textStorage attribute:LSOLinkIndex atIndex:index effectiveRange:NULL];
        if (number && self.activateLink) self.activateLink(number.unsignedIntegerValue);
    }
    return YES; // Application link actions always own navigation, including rejected URLs.
}
- (void)beginBody:(NSFont *)font foreground:(NSColor *)foreground link:(NSColor *)link
       background:(NSColor *)background border:(NSColor *)border spacing:(double)spacing
          padding:(double)padding ruleThickness:(double)thickness imageHeight:(double)maxHeight {
    self.bodyFont = font;
    self.foreground = foreground;
    self.codeBackground = background;
    self.border = border;
    self.blockPadding = padding;
    self.ruleThickness = thickness;
    self.spacing = spacing;
    self.maxImageHeight = maxHeight;
    // Keep AppKit's link cursor and native actions. LiveSplit draws the
    // underline only while the pointer is over that particular link.
    NSMutableDictionary *linkAttributes = [self.text.linkTextAttributes mutableCopy];
    [linkAttributes removeObjectForKey:NSUnderlineStyleAttributeName];
    linkAttributes[NSForegroundColorAttributeName] = link;
    self.text.linkTextAttributes = linkAttributes;
    [self.text.textStorage beginEditing];
}
- (void)appendParagraphBreak {
    [self.text.textStorage appendAttributedString:[[NSAttributedString alloc] initWithString:@"\n"
        attributes:@{NSParagraphStyleAttributeName:self.paragraph, NSFontAttributeName:self.bodyFont}]];
}
- (void)beginParagraph:(double)size leading:(double)leading trailing:(double)trailing sectionLeft:(double)sectionLeft rtl:(BOOL)rtl
                  bold:(BOOL)bold code:(BOOL)code row:(NSInteger)row column:(NSUInteger)column
               columns:(NSUInteger)columns heading:(NSUInteger)heading {
    if (self.paragraph) [self appendParagraphBreak];
    self.paragraphStart = self.text.textStorage.length;
    self.bold = bold; self.code = code; self.size = size;
    self.paragraph = [NSMutableParagraphStyle new];
    self.paragraph.headerLevel = heading;
    self.paragraph.baseWritingDirection = rtl ? NSWritingDirectionRightToLeft : NSWritingDirectionLeftToRight;
    self.paragraph.alignment = NSTextAlignmentNatural;
    self.sectionLeft = sectionLeft;
    // Sections inset a whole row, including its background. AppKit already
    // provides the cell padding, so leave only the remaining text inset here.
    if (row >= 0) {
        leading -= self.blockPadding;
        trailing -= self.blockPadding;
    } else if (rtl) {
        trailing += sectionLeft;
    } else {
        leading += sectionLeft;
    }
    self.paragraph.headIndent = self.paragraph.firstLineHeadIndent = leading;
    self.paragraph.tailIndent = -trailing;
    self.paragraph.paragraphSpacing = self.spacing;
    if (row >= 0) {
        if (!self.table || (row == 0 && column == 0)) {
            self.table = [NSTextTable new];
            self.table.numberOfColumns = columns;
            [self.table setWidth:sectionLeft type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockMargin edge:NSMinXEdge];
            self.table.layoutAlgorithm = NSTextTableFixedLayoutAlgorithm;
        }
        NSTextTableBlock *cell = [[NSTextTableBlock alloc] initWithTable:self.table startingRow:row
            rowSpan:1 startingColumn:column columnSpan:1];
        [cell setValue:100.0/MAX(1,columns) type:NSTextBlockPercentageValueType forDimension:NSTextBlockWidth];
        cell.backgroundColor = self.codeBackground;
        [cell setWidth:self.blockPadding type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockPadding];
        // Adjoining cells form a single band. AppKit counts paragraph spacing
        // inside the cell, so put the inter-block gap outside the fill instead.
        self.paragraph.paragraphSpacing = 0;
        [cell setWidth:self.spacing type:NSTextBlockAbsoluteValueType forLayer:NSTextBlockMargin edge:NSMaxYEdge];
        self.paragraph.textBlocks = @[cell];
    } else {
        self.table = nil;
    }
}
- (NSMutableDictionary *)attributes:(NSUInteger)flags {
    const BOOL mono = self.code || (flags & 4);
    NSFont *font = mono ? [NSFont monospacedSystemFontOfSize:self.size weight:NSFontWeightRegular] :
        ([NSFont fontWithDescriptor:self.bodyFont.fontDescriptor size:self.size] ?: self.bodyFont);
    NSFontTraitMask traits = (self.bold || (flags & 1) ? NSBoldFontMask : 0) | (flags & 2 ? NSItalicFontMask : 0);
    NSMutableDictionary *attrs = [@{NSForegroundColorAttributeName:self.foreground,
        NSParagraphStyleAttributeName:self.paragraph} mutableCopy];
    if (traits) {
        NSFontManager *manager = NSFontManager.sharedFontManager;
        font = [manager convertFont:font toHaveTrait:traits];
        // The bundled Fira Sans has only a regular face. FontManager can
        // return that same face on success, so test each requested trait.
        // Use real variants where available (including the system code font).
        NSFontTraitMask missing = traits & ~[manager traitsOfFont:font];
        if (missing & NSBoldFontMask) attrs[NSStrokeWidthAttributeName] = @(LSOBoldStrokePercent);
        if (missing & NSItalicFontMask) {
            // Obliqueness as a string attribute is unsupported in TextKit 2.
            // Transform the font itself so layout and drawing use the same face.
            CGAffineTransform matrix = CGAffineTransformMake(1, 0, LSOItalicShear, 1, 0, 0);
            font = CFBridgingRelease(CTFontCreateCopyWithAttributes((__bridge CTFontRef)font, 0, &matrix, NULL));
        }
    }
    attrs[NSFontAttributeName] = font;
    if (mono) attrs[NSBackgroundColorAttributeName] = self.codeBackground;
    if (flags & 8) attrs[NSStrikethroughStyleAttributeName] = @(NSUnderlineStyleSingle);
    return attrs;
}
- (void)appendMarker:(NSString *)marker gap:(double)gap {
    // The marker is selectable text, but lives in the gutter before the
    // body. Only its paragraph's first line hangs; soft wraps, hard breaks
    // and later paragraphs all start on the same body column.
    NSMutableDictionary *attrs = [self attributes:0];
    CGFloat prefixWidth = [marker sizeWithAttributes:attrs].width + gap;
    CGFloat section = self.paragraph.baseWritingDirection == NSWritingDirectionLeftToRight ? self.sectionLeft : 0;
    self.paragraph.headIndent = MAX(self.paragraph.headIndent, section + prefixWidth);
    self.paragraph.firstLineHeadIndent = self.paragraph.headIndent;
    NSMutableParagraphStyle *hanging = self.paragraph.mutableCopy;
    hanging.firstLineHeadIndent -= prefixWidth;
    attrs[NSParagraphStyleAttributeName] = hanging;
    NSTextStorage *storage = self.text.textStorage;
    [storage appendAttributedString:[[NSAttributedString alloc] initWithString:marker attributes:attrs]];
    // Use a monospaced separator with the desired advance. Its blank glyph
    // remains an ordinary space for selection and plain-text Copy.
    NSFont *spaceFont = [NSFont monospacedSystemFontOfSize:self.size weight:NSFontWeightRegular];
    CGFloat advance = [@" " sizeWithAttributes:@{NSFontAttributeName:spaceFont}].width;
    attrs[NSFontAttributeName] = [spaceFont fontWithSize:self.size * gap / advance];
    [storage appendAttributedString:[[NSAttributedString alloc] initWithString:@" " attributes:attrs]];
}
- (void)appendText:(NSString *)value flags:(NSUInteger)flags picture:(BOOL)picture
              link:(NSURL *)url index:(NSUInteger)index help:(NSString *)help {
    NSMutableDictionary *attrs = [self attributes:flags];
    if (help.length) attrs[NSToolTipAttributeName] = help;
    if (url) {
        attrs[NSLinkAttributeName] = url;
        attrs[LSOLinkIndex] = @(index);
    }
    if (picture) {
        LSOPicture *cell = [LSOPicture new];
        cell.alternative = value;
        cell.attributes = attrs.copy;
        NSTextAttachment *attachment = [NSTextAttachment new];
        attachment.attachmentCell = cell;
        attrs[NSAttachmentAttributeName] = attachment;
        [self.pictures addObject:cell];
        [self.pictureRanges addObject:[NSValue valueWithRange:NSMakeRange(self.text.textStorage.length,1)]];
        value = @"\uFFFC";
    }
    NSRange range = NSMakeRange(self.text.textStorage.length,value.length);
    [self.text.textStorage appendAttributedString:[[NSAttributedString alloc] initWithString:value attributes:attrs]];
    if (url && value.length) {
        if (index == self.links.count) [self.links addObject:[NSValue valueWithRange:range]];
        else if (index < self.links.count) self.links[index] = [NSValue valueWithRange:NSUnionRange(self.links[index].rangeValue,range)];
    }
}
- (void)endBody {
    // A final empty cell or thematic break has no following paragraph to
    // supply its terminator. AppKit needs one character to carry the block
    // style; a paragraph break keeps decoration out of copied plain text.
    if (self.paragraph.textBlocks.count && self.paragraphStart == self.text.textStorage.length) {
        [self appendParagraphBreak];
    }
    [self.text.textStorage endEditing];
    [self.text setSelectedRange:NSMakeRange(0,0)];
}
- (void)setPicture:(NSUInteger)index data:(NSData *)png {
    self.pictures[index].image = png ? [[NSImage alloc] initWithData:png] : nil;
    self.pictures[index].image.accessibilityDescription = self.pictures[index].alternative;
    self.lastWidth = -1;
}
- (double)measureWidth:(double)width {
    width = MAX(1,width);
    if (width == self.lastWidth) return self.measuredHeight;
    self.lastWidth = width;
    for (NSUInteger i=0; i<self.pictures.count; ++i) {
        LSOPicture *pic = self.pictures[i];
        NSSize natural = pic.image ? pic.image.size : [pic.alternative sizeWithAttributes:pic.attributes];
        CGFloat factor = MIN(1,MIN(width/MAX(1,natural.width),self.maxImageHeight/MAX(1,natural.height)));
        pic.displaySize = NSMakeSize(MAX(1,natural.width*factor),MAX(1,natural.height*factor));
        [self.text.textStorage edited:NSTextStorageEditedAttributes range:self.pictureRanges[i].rangeValue changeInLength:0];
    }
    self.text.textContainer.containerSize = NSMakeSize(width,CGFLOAT_MAX);
    NSTextLayoutManager *layout = self.text.textLayoutManager;
    CGFloat height = 0;
    if (layout) {
        [layout ensureLayoutForRange:layout.documentRange];
        __block CGFloat bottom = 0;
        [layout enumerateTextLayoutFragmentsFromLocation:layout.documentRange.location options:0
            usingBlock:^BOOL(NSTextLayoutFragment *fragment) {
                bottom = MAX(bottom,NSMaxY(fragment.layoutFragmentFrame)); return YES;
            }];
        height = bottom;
    } else {
        // TextKit can switch to its compatibility layout for rich text tables.
        // Asking for layoutManager on a TextKit 2 view would *cause* that switch.
        NSLayoutManager *legacy = self.text.layoutManager;
        [legacy ensureLayoutForTextContainer:self.text.textContainer];
        height = NSMaxY([legacy usedRectForTextContainer:self.text.textContainer]);
    }
    self.measuredHeight = ceil(height);
    return self.measuredHeight;
}
- (BOOL)hasKeyboardLinkSelection {
    NSNumber *link = self.text.keyboardLink;
    if (!link || link.unsignedIntegerValue >= self.links.count) return NO;
    return self.text.selectedRanges.count == 1 &&
        NSEqualRanges(self.text.selectedRange, self.links[link.unsignedIntegerValue].rangeValue);
}
- (BOOL)handleLinkReturn:(BOOL)repeat {
    if (![self hasKeyboardLinkSelection] || !self.activateLink) return NO;
    // A held Return is still owned by the link, but activates it only once.
    if (!repeat) self.activateLink(self.text.keyboardLink.unsignedIntegerValue);
    return YES;
}
- (BOOL)focusLink:(NSUInteger)i {
    if (i >= self.links.count || !self.window || ![self.window makeFirstResponder:self.text]) return NO;
    [self.text setSelectedRange:self.links[i].rangeValue];
    self.text.keyboardLink = @(i);
    self.text.revealAfterKey = YES;
    [self.text scrollRangeToVisible:self.links[i].rangeValue];
    self.text.revealAfterKey = NO;
    // Refocusing the same link after scrolling can leave its selected range
    // unchanged. The retained viewport still needs to consume the new reveal.
    if (self.documentChanged) self.documentChanged();
    return YES;
}
@end

// Retained result, balanced by the Rust host. All calls and teardown are on
// the AppKit thread. Neither the text delegate nor the callback retains Rust's view.
NSView *LSOCreateDocument(NSString *label) NS_RETURNS_RETAINED;
NSView *LSOCreateDocument(NSString *label) {
    [NSApplication sharedApplication];
    LSODocument *doc = [LSODocument new];
    doc.clipsToBounds = YES;
    doc.pictures = [NSMutableArray new];
    doc.pictureRanges = [NSMutableArray new];
    doc.links = [NSMutableArray new];
    doc.lastWidth = -1;
    LSODocumentText *text = [[LSODocumentText alloc] initUsingTextLayoutManager:YES];
    text.editable = NO; text.selectable = YES; text.richText = YES;
    text.drawsBackground = NO;
    text.textContainerInset = NSZeroSize;
    text.textContainer.lineFragmentPadding = 0;
    text.textContainer.widthTracksTextView = NO;
    text.horizontallyResizable = NO; text.verticallyResizable = NO;
    text.delegate = doc;
    [text setAccessibilityLabel:label];
    doc.text = text;
    [NSNotificationCenter.defaultCenter addObserver:doc selector:@selector(layoutManagerChanged:)
        name:NSTextViewDidSwitchToNSLayoutManagerNotification object:text];
    doc.readingOrder = [LSOReadingOrder new];
    doc.readingOrder.text = text;
    text.readingOrder = doc.readingOrder;
    [doc addSubview:text];
    return doc;
}
