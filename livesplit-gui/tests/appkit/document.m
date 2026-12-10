// Standalone AppKit-thread regression for the read-only Markdown view. Build
// with "clang -fobjc-arc -framework AppKit -framework CoreText document.m -o document-check".
// The events stay inside this process; Copy uses a private pasteboard.
#import "../../src/platform/os/macos/document/view.m"

static NSArray *copySelection(NSTextView *text) {
    NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
    BOOL written = [text writeSelectionToPasteboard:board types:text.writablePasteboardTypes];
    NSString *value = [board stringForType:NSPasteboardTypeString];

    [board releaseGlobally];
    NSCAssert(written && value.length, @"expected nonempty native copy for %@", text.selectedRanges);
    return @[text.selectedRanges.copy, value];
}

static NSArray *extendSelection(NSTextView *text) {
    [text setSelectedRange:NSMakeRange(0,0)];
    for (NSUInteger i = 0; i < 5; i++) [text moveRightAndModifySelection:nil];
    NSCAssert(text.selectedRanges.count == 2, @"bidi prefix must have two storage ranges: %@", text.selectedRanges);
    return copySelection(text);
}

static NSEvent *mouse(NSWindow *window, NSEventType type, NSPoint point, NSInteger number) {
    return [NSEvent mouseEventWithType:type location:point modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil eventNumber:number clickCount:1 pressure:type == NSEventTypeLeftMouseUp ? 0 : 1];
}

static NSArray *dragSelection(NSTextView *text) {
    NSWindow *window = text.window;
    [text setSelectedRange:NSMakeRange(text.string.length,0)];
    NSRect first = [window convertRectFromScreen:[text firstRectForCharacterRange:NSMakeRange(0,1) actualRange:NULL]];
    NSRect hebrew = [window convertRectFromScreen:[text firstRectForCharacterRange:NSMakeRange(6,1) actualRange:NULL]];
    NSPoint from = NSMakePoint(NSMinX(first)+0.1,NSMidY(first));
    NSPoint to = NSMakePoint(NSMaxX(hebrew)-0.1,NSMidY(hebrew));
    // TextKit's mouseDown tracks subsequent drag/up events from NSApplication.
    // Posting the release alone loses the drag sample on modern AppKit.
    [NSApp postEvent:mouse(window,NSEventTypeLeftMouseUp,to,3) atStart:YES];
    [NSApp postEvent:mouse(window,NSEventTypeLeftMouseDragged,to,2) atStart:YES];
    [text mouseDown:mouse(window,NSEventTypeLeftMouseDown,from,1)];
    // Some views track subsequent events through NSWindow's normal delivery.
    // Dispatch only samples that were left in the application queue.
    for (;;) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp
            untilDate:NSDate.distantPast inMode:NSDefaultRunLoopMode dequeue:YES];
        if (!event) break;
        if (event.type == NSEventTypeLeftMouseDragged) [text mouseDragged:event];
        else [text mouseUp:event];
    }
    return copySelection(text);
}

// Capture the same word through the real text view each time. FontManager
// can return a font with the requested size but no visible emphasis, and
// TextKit 2 ignores some attributes that worked with its older layout engine.
static NSData *glyphMask(NSWindow *window, NSFont *font, NSUInteger flags, BOOL heading, NSUInteger *ink) {
    LSODocument *doc = (LSODocument *)LSOCreateDocument(@"font fixture");
    doc.frame = window.contentView.bounds;
    doc.text.frame = doc.bounds;
    doc.text.drawsBackground = YES;
    // White text on black makes a weak synthetic stroke especially apparent.
    doc.text.backgroundColor = NSColor.blackColor;
    [window.contentView addSubview:doc];
    [doc beginBody:font foreground:NSColor.whiteColor link:NSColor.linkColor
        background:NSColor.blackColor border:NSColor.grayColor spacing:0 padding:8 ruleThickness:1 imageHeight:100];
    [doc beginParagraph:14 leading:0 trailing:0 sectionLeft:0 rtl:NO bold:heading code:NO row:-1 column:0 columns:0 heading:heading ? 1 : 0];
    [doc appendText:@"brass key" flags:flags picture:NO link:nil index:0 help:nil];
    [doc endBody];
    [doc measureWidth:doc.bounds.size.width];

    NSRect sample = NSMakeRect(0, 0, 260, 48);
    NSBitmapImageRep *bitmap = [doc.text bitmapImageRepForCachingDisplayInRect:sample];
    [doc.text cacheDisplayInRect:sample toBitmapImageRep:bitmap];
    NSMutableData *mask = [NSMutableData dataWithLength:bitmap.pixelsWide * bitmap.pixelsHigh];
    uint8_t *pixels = mask.mutableBytes;
    *ink = 0;
    for (NSInteger y = 0; y < bitmap.pixelsHigh; y++) {
        for (NSInteger x = 0; x < bitmap.pixelsWide; x++) {
            NSColor *color = [[bitmap colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.genericGrayColorSpace];
            uint8_t coverage = (uint8_t)lround(255 * color.whiteComponent * color.alphaComponent);
            *pixels++ = coverage;
            *ink += coverage;
        }
    }
    [doc removeFromSuperview];
    return mask;
}

static void checkEmphasis(NSWindow *window, const char *path) {
    NSData *bytes = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:path]];
    NSCAssert(bytes.length, @"pass the bundled application font as the second argument");
    CTFontDescriptorRef descriptor = CTFontManagerCreateFontDescriptorFromData((__bridge CFDataRef)bytes);
    NSCAssert(descriptor, @"invalid fixture font");
    NSFont *font = CFBridgingRelease(CTFontCreateWithFontDescriptor(descriptor, 18, NULL));
    CFRelease(descriptor);

    NSUInteger normalInk, boldInk, italicInk, bothInk, headingInk;
    NSData *normal = glyphMask(window,font,0,NO,&normalInk);
    NSData *bold = glyphMask(window,font,1,NO,&boldInk);
    NSData *italic = glyphMask(window,font,2,NO,&italicInk);
    NSData *both = glyphMask(window,font,3,NO,&bothInk);
    NSData *heading = glyphMask(window,font,0,YES,&headingInk);
    // Genuine Fira Sans Bold adds about 44% ink to this phrase at body size.
    // Leave room for rasterizer differences while rejecting barely visible emphasis.
    const double minimumBoldRatio = 1.25;
    NSCAssert(normalInk > 0 && boldInk >= normalInk * minimumBoldRatio
        && bothInk >= italicInk * minimumBoldRatio, @"bold must visibly thicken the glyphs");
    NSCAssert(![normal isEqual:italic] && ![bold isEqual:both], @"italic must change the glyph shape");
    NSCAssert([bold isEqual:heading], @"headings must receive the same bold treatment");
}

// A stand-in for the winit view that receives dialog and traversal keys.
@interface LSOKeyHost : NSView
@property NSUInteger downs, ups;
@end
@implementation LSOKeyHost
- (BOOL)acceptsFirstResponder { return YES; }
// The rendering host forwards pointer events without entering a tracking loop.
// Leave the queued mouse-up for the document's native link gesture.
- (void)mouseDown:(NSEvent *)event {}
- (void)mouseUp:(NSEvent *)event {}
- (void)keyDown:(NSEvent *)event { self.downs++; }
- (void)keyUp:(NSEvent *)event { self.ups++; }
@end

static void sendKey(NSTextView *text, unsigned short key, NSString *characters, BOOL repeat) {
    NSUInteger count = repeat ? 3 : 2;
    for (NSUInteger i = 0; i < count; i++) {
        NSEventType type = i + 1 == count ? NSEventTypeKeyUp : NSEventTypeKeyDown;
        NSEvent *event = [NSEvent keyEventWithType:type location:NSZeroPoint
            modifierFlags:0 timestamp:0 windowNumber:text.window.windowNumber context:nil
            characters:characters charactersIgnoringModifiers:characters isARepeat:(repeat && i == 1) keyCode:key];
        if (type == NSEventTypeKeyDown) [text keyDown:event];
        else [text keyUp:event];
    }
}

// Compare the actual pixels with AppKit's explicit underlined and plain link
// styles. Both layout engines can override attributes when drawing a link.
static NSData *linkPixels(NSTextView *text, NSRange range) {
    [text displayIfNeeded];
    NSRect screen = [text firstRectForCharacterRange:range actualRange:NULL];
    NSRect rect = NSIntegralRect([text convertRect:[text.window convertRectFromScreen:screen] fromView:nil]);
    NSBitmapImageRep *bitmap = [text bitmapImageRepForCachingDisplayInRect:rect];
    [text cacheDisplayInRect:rect toBitmapImageRep:bitmap];
    return [NSData dataWithBytes:bitmap.bitmapData length:bitmap.bytesPerRow * bitmap.pixelsHigh];
}

static LSODocument *linkFixture(NSWindow *window, BOOL legacy, NSNumber *underline) {
    LSODocument *doc = (LSODocument *)LSOCreateDocument(@"hover fixture");
    if (legacy) (void)doc.text.layoutManager;
    doc.frame = doc.text.frame = window.contentView.bounds;
    doc.text.drawsBackground = YES;
    doc.text.backgroundColor = NSColor.whiteColor;
    [window.contentView addSubview:doc];
    [doc beginBody:[NSFont systemFontOfSize:18] foreground:NSColor.textColor link:NSColor.linkColor
        background:NSColor.textBackgroundColor border:NSColor.separatorColor spacing:0 padding:8 ruleThickness:1 imageHeight:100];
    if (underline) {
        NSMutableDictionary *style = doc.text.linkTextAttributes.mutableCopy;
        style[NSUnderlineStyleAttributeName] = underline;
        doc.text.linkTextAttributes = style;
    }
    [doc beginParagraph:18 leading:0 trailing:0 sectionLeft:0 rtl:NO bold:NO code:NO row:-1 column:0 columns:0 heading:0];
    NSURL *url = [NSURL URLWithString:@"https://example.org"];
    [doc appendText:@"FIRST" flags:1 picture:NO link:url index:0 help:nil];
    [doc appendText:@" LINK" flags:0 picture:NO link:url index:0 help:nil];
    [doc appendText:@" plain " flags:0 picture:NO link:nil index:0 help:nil];
    [doc appendText:@"NEXT" flags:0 picture:NO link:url index:1 help:nil];
    [doc endBody];
    [doc measureWidth:doc.bounds.size.width];
    return doc;
}

static NSAttributedString *copiedLink(NSTextView *text, NSRange range) {
    [text setSelectedRange:range];
    NSPasteboard *board = [NSPasteboard pasteboardWithUniqueName];
    BOOL written = [text writeSelectionToPasteboard:board types:text.writablePasteboardTypes];
    NSAttributedString *copied = [[NSAttributedString alloc] initWithRTF:[board dataForType:NSPasteboardTypeRTF]
        documentAttributes:NULL];
    [board releaseGlobally];
    [text setSelectedRange:NSMakeRange(0,0)];
    NSCAssert(written && copied.length, @"AppKit must export the selected link as rich text");
    return copied;
}

static void checkLinkHover(NSWindow *window, BOOL legacy) {
    LSODocument *doc = linkFixture(window, legacy, @(NSUnderlineStyleNone));
    NSRange first = doc.links[0].rangeValue, next = doc.links[1].rangeValue;
    NSData *plain = linkPixels(doc.text,first), *plainNext = linkPixels(doc.text,next);
    [doc removeFromSuperview];
    doc = linkFixture(window, legacy, @(NSUnderlineStyleSingle));
    NSData *line = linkPixels(doc.text,first), *lineNext = linkPixels(doc.text,next);
    [doc removeFromSuperview];
    NSCAssert(![plain isEqual:line] && ![plainNext isEqual:lineNext], @"fixture must resolve underline pixels");
    doc = linkFixture(window, legacy, nil);
    LSODocumentText *text = doc.text;
    NSCAssert([linkPixels(text,first) isEqual:plain], @"idle link must be plain");
    NSAttributedString *idleCopy = copiedLink(text,first);

    NSRect last = [window convertRectFromScreen:[text firstRectForCharacterRange:
        NSMakeRange(NSMaxRange(first)-1,1) actualRange:NULL]];
    NSPoint hover = NSMakePoint(NSMaxX(last)-0.25, NSMidY(last));
    [text mouseMoved:mouse(window,NSEventTypeMouseMoved,hover,1)];
    NSCAssert(NSEqualRanges(text.hoveredLink,first), @"expected %@ got %@; nearest character %lu at %@",
        NSStringFromRange(first),NSStringFromRange(text.hoveredLink),
        (unsigned long)[text characterIndexForPoint:[window convertPointToScreen:hover]],NSStringFromPoint(hover));
    NSCAssert([linkPixels(text,first) isEqual:line] && [linkPixels(text,next) isEqual:plainNext],
        @"hover must underline one logical link across emphasis spans (legacy %d, still plain %d, other changed %d)",legacy,
        [linkPixels(text,first) isEqual:plain], ![linkPixels(text,next) isEqual:plainNext]);
    NSRect other = [window convertRectFromScreen:[text firstRectForCharacterRange:next actualRange:NULL]];
    [text mouseMoved:mouse(window,NSEventTypeMouseMoved,NSMakePoint(NSMidX(other),NSMidY(other)),2)];
    NSCAssert([linkPixels(text,first) isEqual:plain] && [linkPixels(text,next) isEqual:lineNext],
        @"links to the same URL must have independent hover");
    [text mouseMoved:mouse(window,NSEventTypeMouseMoved,NSMakePoint(NSMaxX(other)+20,NSMidY(other)),3)];
    NSCAssert([linkPixels(text,next) isEqual:plainNext], @"trailing whitespace must clear hover");
    // The pointer is on the continuation line. The first line is part of the
    // same anchor and must gain its underline too.
    NSRect firstLine = [window convertRectFromScreen:[text firstRectForCharacterRange:NSMakeRange(0,1) actualRange:NULL]];
    [doc measureWidth:60];
    NSRect continuation = [window convertRectFromScreen:[text firstRectForCharacterRange:
        NSMakeRange(NSMaxRange(first)-1,1) actualRange:NULL]];
    NSCAssert(NSMidY(firstLine) != NSMidY(continuation), @"fixture link must wrap");
    NSData *idleLine = linkPixels(text,NSMakeRange(0,5));
    [text mouseMoved:mouse(window,NSEventTypeMouseMoved,NSMakePoint(NSMidX(continuation),NSMidY(continuation)),4)];
    NSCAssert(![linkPixels(text,NSMakeRange(0,5)) isEqual:idleLine], @"hover decorates every line of a link");
    NSCAssert([idleCopy isEqualToAttributedString:copiedLink(text,first)], @"hover must not change copied rich text");
    NSCAssert((text.textLayoutManager == nil) == legacy, @"hover must preserve the layout engine");
    [doc removeFromSuperview];
}

static void checkRichDocument(NSWindow *window, const char *openPath, const char *addressPath) {
    LSODocument *doc = (LSODocument *)LSOCreateDocument(@"rich fixture");
    NSData *open = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:openPath]];
    NSData *address = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:addressPath]];
    [doc setOpenLabel:@"fixture.open" address:@"fixture.address" copy:@"fixture.copy" selectAll:@"fixture.all"
             openIcon:open addressIcon:address];
    [doc beginBody:[NSFont systemFontOfSize:18] foreground:NSColor.textColor
        link:NSColor.linkColor background:NSColor.textBackgroundColor border:NSColor.separatorColor
        spacing:4 padding:8 ruleThickness:1 imageHeight:100];
    [doc beginParagraph:20 leading:0 trailing:0 sectionLeft:0 rtl:YES bold:YES code:NO row:-1 column:0 columns:0 heading:2];
    [doc appendText:@"שלום" flags:0 picture:NO link:nil index:0 help:nil];
    [doc beginParagraph:18 leading:8 trailing:8 sectionLeft:0 rtl:NO bold:NO code:NO row:0 column:0 columns:2 heading:0];
    NSURL *url = [NSURL URLWithString:@"https://example.org/"];
    [doc appendText:@"Link" flags:0 picture:NO link:url index:0 help:@"fixture.help"];
    [doc beginParagraph:18 leading:8 trailing:8 sectionLeft:0 rtl:NO bold:NO code:NO row:0 column:1 columns:2 heading:0];
    [doc appendText:@"fixture.alt" flags:0 picture:YES link:nil index:0 help:nil];
    [doc endBody];
    NSTextStorage *storage = doc.text.textStorage;
    NSCAssert([doc.text.linkTextAttributes[NSCursorAttributeName] isEqual:NSCursor.pointingHandCursor],
        @"the theme must preserve AppKit's hand cursor on links");
    NSParagraphStyle *heading = [storage attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:NULL];
    NSCAssert(heading.headerLevel == 2 && heading.baseWritingDirection == NSWritingDirectionRightToLeft, @"heading metadata");
    NSRange link = [storage.string rangeOfString:@"Link"];
    NSEvent *rightClick = mouse(window, NSEventTypeRightMouseDown, NSZeroPoint, 1);
    NSMenu *linkMenu = [doc textView:doc.text menu:[NSMenu new] forEvent:rightClick atIndex:link.location];
    NSCAssert([linkMenu itemAtIndex:0].image.isTemplate && [linkMenu itemAtIndex:1].image.isTemplate,
        @"AppKit must be able to tint both link actions");
    NSCAssert([[storage attribute:NSLinkAttributeName atIndex:link.location effectiveRange:NULL] isEqual:url], @"native link destination");
    NSParagraphStyle *cell = [storage attribute:NSParagraphStyleAttributeName atIndex:link.location effectiveRange:NULL];
    NSCAssert(cell.textBlocks.count == 1, @"native table cell");
    NSCAssert([doc measureWidth:300] > 0, @"rich document must lay out");
    [doc.text setSelectedRange:link];
    NSImage *image = [NSImage imageWithSize:NSMakeSize(16,12) flipped:NO drawingHandler:^BOOL(NSRect rect) {
        [NSColor.redColor setFill]; NSRectFill(rect); return YES;
    }];
    [doc setPicture:0 data:image.TIFFRepresentation];
    NSCAssert([doc measureWidth:150] > 0 && doc.pictures[0].displaySize.width == 16, @"image must lay out");
    NSCAssert(NSEqualRanges(doc.text.selectedRange,link), @"resizing or replacing an image moved the selection");
    __block NSUInteger activated = NSNotFound;
    __block NSUInteger activations = 0;
    doc.activateLink = ^(NSUInteger index) { activated = index; activations++; };
    // Let TextKit decide whether this is a link click. Calling clickedOnLink:
    // here would skip hit testing and succeed even if no user could open it.
    NSCAssert(![doc focusLink:0], @"an unmounted link cannot claim keyboard focus");
    LSOKeyHost *host = [[LSOKeyHost alloc] initWithFrame:window.contentView.bounds];
    [window.contentView addSubview:host];
    [host addSubview:doc];
    [doc setInputHost:host];
    doc.frame = doc.text.frame = window.contentView.bounds;
    [doc measureWidth:doc.bounds.size.width];
    [doc.text setSelectedRange:NSMakeRange(0,0)];
    [window displayIfNeeded];
    NSRect glyph = [window convertRectFromScreen:[doc.text firstRectForCharacterRange:
        NSMakeRange(link.location,1) actualRange:NULL]];
    NSPoint point = NSMakePoint(NSMidX(glyph), NSMidY(glyph));
    [NSApp postEvent:mouse(window,NSEventTypeLeftMouseUp,point,2) atStart:YES];
    [doc.text mouseDown:mouse(window,NSEventTypeLeftMouseDown,point,1)];
    NSCAssert(activated == 0, @"native link must invoke the original document action");
    activated = NSNotFound;
    NSCAssert([doc focusLink:0] && doc.documentFocused, @"Tab must take native focus");
    __block NSUInteger changed = 0;
    doc.documentChanged = ^{ changed++; };
    [doc releaseDocumentFocus];
    changed = 0;
    NSCAssert([doc focusLink:0] && changed > 0, @"an unchanged link selection still schedules its reveal");
    activations = 0;
    sendKey(doc.text,kVK_Return,@"\r",YES);
    NSCAssert(activated == 0 && activations == 1 && host.downs == 0, @"a held Return activates the link once");
    [doc.text selectAll:nil];
    activated = NSNotFound;
    sendKey(doc.text,kVK_Return,@"\r",NO);
    sendKey(doc.text,kVK_Escape,@"\e",NO);
    sendKey(doc.text,kVK_Tab,@"\t",NO);
    NSCAssert(activated == NSNotFound && host.downs == 3 && host.ups == 3,
        @"dialog keys reach their host after changing the link selection, including key releases");
    [doc detachFromHost];
    NSCAssert(window.firstResponder == host, @"removing focused Markdown must restore the host responder");
    [host removeFromSuperview];
}

// Inspect vertical strips inside the left and right edges and at the column
// boundary. A grid line, a missing empty cell, or a divider that stops short
// changes the sequence of colors there, even when the text still lays out.
static void checkBlockPaint(NSBitmapImageRep *bitmap, NSInteger x, CGFloat scale, BOOL inside) {
    NSMutableString *bands = [NSMutableString new];
    NSUInteger rulePixels = 0;
    NSInteger previous = 0;
    for (NSInteger y = 0; y < bitmap.pixelsHigh; y++) {
        NSColor *c = [[bitmap colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        BOOL red = c.alphaComponent > 0.8 && c.redComponent > 0.7 && c.greenComponent < 0.4 && c.blueComponent < 0.4;
        BOOL blue = c.alphaComponent > 0.8 && c.blueComponent > 0.7 && c.redComponent < 0.4 && c.greenComponent < 0.4;
        NSInteger band = red ? 1 : blue ? 2 : 0;
        if (band && band != previous) [bands appendString:red ? @"R" : @"B"];
        if (red) rulePixels++;
        previous = band;
    }
    NSCAssert([bands isEqual:(inside ? @"RBBR" : @"")], @"expected divider, spaced rows, and trailing divider at %ld: %@",x,bands);
    NSCAssert(rulePixels == (inside ? 2 * scale : 0), @"each divider must be one point thick, got %lu pixels total",rulePixels);
}

static NSRect characterRect(NSTextView *text, NSRange range) {
    NSRect screen = [text firstRectForCharacterRange:range actualRange:NULL];
    return [text convertRect:[text.window convertRectFromScreen:screen] fromView:nil];
}

// TextKit 1 includes trailing whitespace and bidi caret alternatives in its
// character rectangles. Measure the painted leading edge for the visible
// alignment; use the last, unmarked hard line as the same-font reference.
static CGFloat bodyInkEdge(NSTextView *text, NSRect line, BOOL rtl) {
    NSRect rect = NSMakeRect(0, NSMidY(line)-4, NSWidth(text.bounds), 8);
    NSBitmapImageRep *bitmap = [text bitmapImageRepForCachingDisplayInRect:rect];
    [text cacheDisplayInRect:rect toBitmapImageRep:bitmap];
    for (NSInteger i = 0; i < bitmap.pixelsWide; i++) {
        NSInteger x = rtl ? bitmap.pixelsWide-1-i : i;
        for (NSInteger y = 0; y < bitmap.pixelsHigh; y++) {
            NSColor *c = [[bitmap colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            if (c.alphaComponent > 0.4 && (c.blueComponent-c.redComponent) > 0.4) {
                return x*rect.size.width/bitmap.pixelsWide;
            }
        }
    }
    NSCAssert(NO, @"expected ink in %@", NSStringFromRect(rect));
    return 0;
}

static void checkListIndent(NSWindow *window, NSString *marker, BOOL rtl, CGFloat leading, CGFloat section, BOOL legacy) {
    LSODocument *doc = (LSODocument *)LSOCreateDocument(@"list fixture");
    if (legacy) (void)doc.text.layoutManager;
    [window.contentView addSubview:doc];
    [doc beginBody:[NSFont systemFontOfSize:14] foreground:NSColor.textColor link:NSColor.linkColor
        background:NSColor.textBackgroundColor border:NSColor.separatorColor spacing:0 padding:8 ruleThickness:1 imageHeight:100];
    [doc beginParagraph:14 leading:leading trailing:2 sectionLeft:section rtl:rtl bold:NO code:NO row:-1 column:0 columns:0 heading:0];
    [doc appendMarker:marker gap:6];
    NSString *word = rtl ? @"שלום" : @"word";
    NSString *content = [NSString stringWithFormat:@"%@ %@ %@ %@ %@ %@\n%@", word,word,word,word,word,word,word];
    [doc appendText:content flags:0 picture:NO link:nil index:0 help:nil];
    [doc.text.textStorage addAttribute:NSForegroundColorAttributeName value:NSColor.redColor range:NSMakeRange(0,marker.length)];
    [doc.text.textStorage addAttribute:NSForegroundColorAttributeName value:NSColor.blueColor
        range:NSMakeRange(marker.length+1,content.length)];
    [doc endBody];
    CGFloat width = 128;
    CGFloat height = [doc measureWidth:width];
    doc.frame = doc.text.frame = NSMakeRect(0,0,width,height);
    NSUInteger bodyStart = marker.length + 1;
    NSRect body = characterRect(doc.text,NSMakeRange(bodyStart,word.length));
    CGFloat prefix = [marker sizeWithAttributes:@{NSFontAttributeName:[NSFont systemFontOfSize:14]}].width + 6;
    CGFloat column = MAX(leading, prefix);
    CGFloat expected = rtl ? width-column : section+column;
    CGFloat edge = rtl ? NSMaxX(body) : NSMinX(body);
    NSRect markerRect = characterRect(doc.text,NSMakeRange(0,marker.length));
    CGFloat gap = rtl ? NSMinX(markerRect)-NSMaxX(body) : NSMinX(body)-NSMaxX(markerRect);
    NSRect last = characterRect(doc.text,NSMakeRange(doc.text.string.length-word.length,word.length));
    CGFloat reference = bodyInkEdge(doc.text,last,rtl);
    NSCAssert(fabs(reference-expected) < 2, @"body column must follow the leading indent and physical section margin");
    NSCAssert(fabs(bodyInkEdge(doc.text,body,rtl)-reference) <= 0.5, @"%@ first line edge %.2f should align with %.2f, legacy %d, rtl %d",marker,bodyInkEdge(doc.text,body,rtl),reference,legacy,rtl);
    if (!rtl) NSCAssert(fabs(edge-expected) < 0.5 && fabs(gap-6) < 0.5, @"marker must hang outside the body by the theme gap");
    NSUInteger lines = 1;
    CGFloat y = NSMinY(body);
    for (NSUInteger i = 1; i < 7; i++) {
        NSRect wordRect = characterRect(doc.text,NSMakeRange(bodyStart+i*(word.length+1),word.length));
        if (NSMinY(wordRect) == y) continue;
        y = NSMinY(wordRect);
        lines++;
        NSCAssert(fabs(bodyInkEdge(doc.text,wordRect,rtl)-reference) <= 0.5, @"wrapped line must align with the authored hard line");
    }
    NSCAssert(lines >= 3, @"fixture must exercise both a soft wrap and an authored line break");
    NSString *expectedText = [NSString stringWithFormat:@"%@ %@",marker,content];
    [doc.text selectAll:nil];
    NSCAssert([copySelection(doc.text)[1] isEqualToString:expectedText], @"hanging indent must preserve copied text");
    [doc removeFromSuperview];
}

static void checkDocumentBlocks(NSWindow *window, CGFloat section) {
    [window setContentSize:NSMakeSize(400,240)];
    LSODocument *doc = (LSODocument *)LSOCreateDocument(@"block fixture");
    [window.contentView addSubview:doc];
    [doc beginBody:[NSFont systemFontOfSize:14] foreground:NSColor.whiteColor link:NSColor.greenColor
        background:NSColor.blueColor border:NSColor.redColor spacing:10 padding:8 ruleThickness:1 imageHeight:100];
    [doc beginParagraph:14 leading:0 trailing:0 sectionLeft:section rtl:NO bold:NO code:NO row:-1 column:0 columns:0 heading:0];
    [doc appendDivider];
    for (NSInteger row = 0; row < 2; row++) {
        for (NSUInteger col = 0; col < 2; col++) {
            [doc beginParagraph:14 leading:8 trailing:8 sectionLeft:section rtl:NO bold:NO code:NO row:row column:col columns:2 heading:0];
            if (row == 0 || col == 0) [doc appendText:@"cell" flags:0 picture:NO link:nil index:0 help:nil];
        }
    }
    [doc beginParagraph:14 leading:0 trailing:0 sectionLeft:section rtl:NO bold:NO code:NO row:-1 column:0 columns:0 heading:0];
    [doc appendDivider];
    [doc endBody];
    [doc measureWidth:320];
    // AppKit can choose its compatibility layout on the next run-loop turn.
    // The first measurement at the original width must then use its real height.
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]];
    CGFloat settled = [doc measureWidth:320];
    [doc measureWidth:319];
    NSCAssert([doc measureWidth:320] == settled, @"cached height came from the previous layout engine");
    for (NSNumber *width in @[@320,@180]) {
        CGFloat w = width.doubleValue;
        CGFloat height = [doc measureWidth:w];
        doc.frame = doc.text.frame = NSMakeRect(0,0,w,height);
        [window displayIfNeeded];
        NSRect rect = doc.text.bounds;
        NSBitmapImageRep *bitmap = [doc.text bitmapImageRepForCachingDisplayInRect:rect];
        [doc.text cacheDisplayInRect:rect toBitmapImageRep:bitmap];
        CGFloat scale = bitmap.pixelsWide / w;
        if (section > 0) checkBlockPaint(bitmap, 1, scale, NO);
        for (NSNumber *x in @[@(section*scale+1),@(bitmap.pixelsWide / 2),@(bitmap.pixelsWide-2)]) {
            checkBlockPaint(bitmap,x.integerValue,scale,YES);
        }
    }
    [doc removeFromSuperview];
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,500,130)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        NSView *container = [NSView new];
        window.contentView = container;
        LSODocument *doc = (LSODocument *)LSOCreateDocument(@"bidi fixture");
        [container addSubview:doc];
        doc.frame = container.bounds;
        doc.text.frame = doc.bounds;
        [doc beginBody:[NSFont systemFontOfSize:18] foreground:NSColor.textColor
            link:NSColor.linkColor background:NSColor.textBackgroundColor border:NSColor.separatorColor
            spacing:0 padding:8 ruleThickness:1 imageHeight:100];
        [doc beginParagraph:18 leading:0 trailing:0 sectionLeft:0 rtl:NO bold:NO code:NO row:-1 column:0 columns:0 heading:0];
        [doc appendText:@"abc אבג def" flags:0 picture:NO link:nil index:0 help:nil];
        [doc endBody];
        NSCAssert([doc measureWidth:500] > 0, @"native text must have a layout");
        NSCAssert(!doc.text.editable && doc.text.selectable, @"document must support read-only selection");
        NSCAssert([doc.text.accessibilityRole isEqual:NSAccessibilityTextAreaRole], @"native AX text area");

        NSTextView *reference = [[NSTextView alloc] initUsingTextLayoutManager:YES];
        reference.editable = NO;
        reference.selectable = YES;
        reference.richText = YES;
        reference.verticallyResizable = NO;
        reference.horizontallyResizable = NO;
        reference.textContainerInset = NSZeroSize;
        reference.textContainer.lineFragmentPadding = 0;
        [reference.textStorage setAttributedString:doc.text.textStorage];
        reference.frame = doc.frame;
        reference.textContainer.widthTracksTextView = NO;
        reference.textContainer.containerSize = doc.text.textContainer.containerSize;
        [reference.textLayoutManager ensureLayoutForRange:reference.textLayoutManager.documentRange];
        // Use the same window and geometry for each sample; no foreground
        // activation or system-level input injection is needed.
        NSTextView *tested = doc.text;
        NSCAssert(argc == 5, @"expected a mode, the bundled font, and both link menu icons");
        BOOL stock = strcmp(argv[1],"stock") == 0;
        if (stock) {
            [doc.text removeFromSuperview];
            [doc addSubview:reference];
            reference.frame = doc.bounds;
            tested = reference;
        }
        [window orderBack:nil];
        [window displayIfNeeded];
        [window makeFirstResponder:tested];
        NSArray *extended = extendSelection(tested);
        NSArray *dragged = dragSelection(tested);
        NSArray *expected = @[@[[NSValue valueWithRange:NSMakeRange(0,4)],
                                [NSValue valueWithRange:NSMakeRange(6,1)]], @"abc ג"];
        NSCAssert([extended isEqual:expected], @"keyboard selection or Copy diverged: %@",extended);
        NSCAssert([dragged isEqual:expected], @"pointer selection or Copy diverged: %@",dragged);
        NSLog(@"%@ selected {0,4} + {6,1} and copied %@ with both gestures",tested.className,dragged[1]);
        if (!stock) {
            // A different field takes focus before LiveSplit removes a dragged
            // selection. Restoring those native ranges and issuing one Delete
            // must remove exactly the exported characters and undo in one step.
            NSArray *ranges = tested.selectedRanges.copy;
            NSString *before = tested.string.copy;
            tested.editable = YES;
            tested.richText = NO;
            tested.allowsUndo = YES;
            [tested setSelectedRange:NSMakeRange(0,0)];
            [tested setSelectedRanges:ranges];
            NSCAssert([copySelection(tested) isEqual:expected], @"plain fields must export the same moved fragments");
            [tested delete:nil];
            NSCAssert([tested.string isEqualToString:@"אב def"], @"discontiguous drag must leave intervening characters");
            [tested.undoManager undo];
            NSCAssert([tested.string isEqualToString:before], @"one undo must restore the entire moved selection");
            checkRichDocument(window, argv[3], argv[4]);
            checkLinkHover(window,NO);
            checkLinkHover(window,YES);
            checkEmphasis(window, argv[2]);
            checkDocumentBlocks(window,0);
            checkDocumentBlocks(window,16);
            for (NSNumber *legacy in @[@NO,@YES]) {
                checkListIndent(window,@"•",NO,26,0,legacy.boolValue);
                checkListIndent(window,@"12.",NO,50,16,legacy.boolValue);
                checkListIndent(window,@"•",YES,42,16,legacy.boolValue);
                checkListIndent(window,@"12.",YES,50,0,legacy.boolValue);
                checkListIndent(window,@"1234.",NO,26,0,legacy.boolValue);
            }
        }
    }
}
