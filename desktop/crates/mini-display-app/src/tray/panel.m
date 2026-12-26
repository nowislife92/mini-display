// A single surface under the status item. AppKit owns window placement and
// input, the Rust views own the snapshot, actions and layout of each row.
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <notify.h>

// The queue file is authoritative. Darwin notifications carry no commands or
// user data, and only wake the tray after the window has closed the file.
static const char* const commandSignal = "com.minidisplay.app.commands";
void md_command_written(void) { notify_post(commandSignal); }
int md_listen_commands(void (*wake)(void)) {
    int token;
    uint32_t result = notify_register_dispatch(commandSignal, &token, dispatch_get_main_queue(),
                                               ^(int __unused token) { wake(); });
    return result == NOTIFY_STATUS_OK ? token : -1;
}
void md_stop_commands(int token) {
    if (token >= 0) notify_cancel(token);
}

// Read the current macOS preferences, including changes made while the app is open.
bool md_reduce_motion(void) {
    return NSThread.isMainThread && NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

uint32_t md_keyboard_focus_color(void) {
    NSColor* c = [NSColor.keyboardFocusIndicatorColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    return ((uint32_t)lround(c.redComponent * 255) << 24) |
           ((uint32_t)lround(c.greenComponent * 255) << 16) |
           ((uint32_t)lround(c.blueComponent * 255) << 8) |
           (uint32_t)lround(c.alphaComponent * 255);
}

// Attach the ink-tight mark and the text to a single native template. The
// gap is part of the attachment layout, independent of the width of a space
// in the system font. AppKit supplies both outside margins and all tint.
void md_status_image(NSStatusItem* item, NSImage* mark, NSString* title, NSString* name, bool waiting, double size) {
    NSStatusBarButton* button = item.button;
    item.length = NSVariableStatusItemLength;
    NSFont* font = [NSFont monospacedDigitSystemFontOfSize:size weight:NSFontWeightRegular];
    NSDictionary* attrs = @{NSFontAttributeName:font, NSForegroundColorAttributeName:NSColor.blackColor};
    CGFloat height = [title sizeWithAttributes:attrs].height;
    // Measure the digit ink rather than the monospaced advance. The first
    // and last glyph otherwise insert their own, unequal side bearings.
    NSRect ink = [title boundingRectWithSize:NSMakeSize(512, 20) options:NSStringDrawingUsesDeviceMetrics
                                 attributes:attrs];
    CGFloat width = ceil(NSWidth(ink)*2)/2;
    CGFloat x = mark.size.width + 4;
    NSSize sizePt = NSMakeSize(title.length ? x + width : mark.size.width, 16);
    NSImage* image = [NSImage imageWithSize:sizePt flipped:NO drawingHandler:^BOOL(NSRect dst) {
        (void)dst;
        [mark drawAtPoint:NSMakePoint(0, round(16 - mark.size.height)/2) // half-point aligned at 2x
                fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
        if (waiting) {
            // A clear halo keeps the dot distinct on both marks. The same
            // template supplies its tint, without changing image bounds.
            NSRect dot = NSMakeRect(mark.size.width - 5, 11, 4, 4);
            [NSGraphicsContext saveGraphicsState];
            CGContextRef cg = NSGraphicsContext.currentContext.CGContext;
            CGContextSetBlendMode(cg, kCGBlendModeDestinationOut);
            CGContextSetGrayFillColor(cg, 0, 1);
            CGContextFillEllipseInRect(cg, NSInsetRect(dot, -1.25, -1.25));
            [NSGraphicsContext restoreGraphicsState];
            [NSColor.blackColor setFill];
            [[NSBezierPath bezierPathWithOvalInRect:dot] fill];
        }
        if (title.length) [title drawAtPoint:NSMakePoint(x - NSMinX(ink), (16-height)/2) withAttributes:attrs];
        return YES;
    }];
    image.template = YES;
    button.title = @"";
    button.imagePosition = NSImageOnly;
    button.image = image;
    button.accessibilityLabel = waiting ? [name stringByAppendingString:@", chat waiting"] : name;
    button.accessibilityValue = title;
}

// Coordinates are fractions of one window, not pixel indices. Copy the
// readings here so a new snapshot can replace its source immediately.
@interface MDUsageCurve : NSView
@property(copy) NSData* samples;
@property BOOL projected;
@property NSPoint end;
@property BOOL dark;
@end

@implementation MDUsageCurve
- (void)drawRect:(NSRect)dirty {
    NSRect graph = NSInsetRect(self.bounds, 3, 3);
    NSPoint (^point)(NSPoint) = ^NSPoint(NSPoint value) {
        return NSMakePoint(NSMinX(graph) + value.x * NSWidth(graph),
                           NSMinY(graph) + value.y * NSHeight(graph));
    };
    NSBezierPath* guide = [NSBezierPath bezierPath];
    [guide moveToPoint:point(NSZeroPoint)];
    [guide lineToPoint:point(NSMakePoint(1, 1))];
    [guide setLineDash:(CGFloat[]){2, 3} count:2 phase:0];
    [[NSColor colorWithWhite:self.dark ? 0.44 : 0.61 alpha:1] setStroke];
    [guide stroke];
    const NSPoint* points = self.samples.bytes;
    NSUInteger count = self.samples.length / sizeof(NSPoint);
    if (!count)
        return;
    NSColor* ink = [NSColor colorWithSRGBRed:217./255 green:119./255 blue:87./255 alpha:1];
    NSBezierPath* actual = [NSBezierPath bezierPath];
    [actual moveToPoint:point(points[0])];
    for (NSUInteger i = 1; i < count; ++i)
        [actual lineToPoint:point(points[i])];
    actual.lineWidth = 2;
    actual.lineJoinStyle = NSLineJoinStyleRound;
    [ink setStroke];
    [actual stroke];
    NSPoint last = point(points[count - 1]);
    if (self.projected) {
        NSBezierPath* projection = [NSBezierPath bezierPath];
        [projection moveToPoint:last];
        [projection lineToPoint:point(self.end)];
        [projection setLineDash:(CGFloat[]){4, 3} count:2 phase:0];
        projection.lineWidth = 1.5;
        [[ink colorWithAlphaComponent:0.7] setStroke];
        [projection stroke];
    }
    [ink setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(last.x-3, last.y-3, 6, 6)] fill];
}
@end

void md_panel_curve(NSView* parent, NSRect frame, const NSPoint* points, size_t count,
                    const NSPoint* projection, bool dark) {
    MDUsageCurve* curve = (MDUsageCurve*)parent.subviews.firstObject;
    if (!curve) {
        curve = [[MDUsageCurve alloc] initWithFrame:frame];
        [parent addSubview:curve];
    }
    curve.frame = frame;
    curve.samples = [NSData dataWithBytes:points length:count*sizeof(NSPoint)];
    curve.dark = dark;
    curve.projected = projection != NULL;
    if (projection) {
        curve.end = *projection;
    }
    curve.needsDisplay = YES;
}

// Implemented by the Rust HeaderView. Populate the latest model synchronously
// before placement, so the first visible frame always has the right height.
@interface NSView (MiniDisplayContent)
- (void)preparePanel:(NSPanel*)panel footer:(NSView*)footer;
@end

@interface MDStatusPanel : NSPanel
@property(weak) NSStatusBarButton* anchor;
@property NSView* body;
@property NSView* foot;
@property NSScrollView* scroll;
@property NSArray<NSButton*>* rows;
@property(weak) NSButton* openButton;
@property(weak) NSButton* pointed;
// Retain the semantic selection, even if a new chat reuses this button.
@property NSInteger pointedTag;
@property SEL pointedAction;
@property BOOL keyboard;
@property BOOL dark;
@property BOOL pressing;
@property BOOL trackingButton;
@property CFTimeInterval spinUntil;
@property CGFloat deskOrigin;
@property BOOL hasDeskSelection;
@property CALayer* focus;
@property CALayer* selection;
@property NSInteger cursor;
// A click made while the panel was still on its way asked for it to open.
// Until it has settled, another one must not close it.
@property BOOL settling;
@property NSUInteger openings;
@property CFTimeInterval holdUntil;
@property id outside;
@property id local;
@end

@implementation MDStatusPanel
- (BOOL)canBecomeKeyWindow {
    return YES;
}
- (BOOL)canBecomeMainWindow {
    return NO;
}

- (NSRect)anchorFrame {
    NSStatusBarButton* button = self.anchor;
    if (!button.window)
        return NSZeroRect;
    return [button.window convertRectToScreen:[button convertRect:button.bounds toView:nil]];
}

- (void)place {
    NSStatusBarButton* anchor = self.anchor;
    if (!anchor.window)
        return;
    NSRect item = [self anchorFrame];
    NSRect screen = anchor.window.screen.frame;
    CGFloat width = NSWidth(self.body.frame);
    // Pin the footer and keep all rows reachable, even with a long wait list.
    CGFloat foot = NSHeight(self.foot.frame);
    CGFloat room = NSMinY(item) - NSMinY(anchor.window.screen.visibleFrame) - 10 - foot;
    CGFloat height = MIN(NSHeight(self.body.frame), MAX(80, room)) + foot;
    self.scroll.frame = NSMakeRect(0, foot, width, height - foot);
    [self.scroll reflectScrolledClipView:self.scroll.contentView];
    CGFloat left = MIN(NSMaxX(screen) - width - 5, MAX(NSMinX(screen) + 5, round(NSMidX(item) - width / 2)));
    [self setFrame:NSMakeRect(left, NSMinY(item) - 4 - height, width, height) display:YES];
}

- (void)closePanel {
    if (self.outside)
        [NSEvent removeMonitor:self.outside];
    if (self.local)
        [NSEvent removeMonitor:self.local];
    self.outside = self.local = nil;
    self.settling = NO;
    [self selectButton:nil pressing:NO];
    self.keyboard = NO;
    self.anchor.state = NSControlStateValueOff;
    self.cursor = -1;
    [self.selection removeFromSuperlayer];
    self.selection = nil;
    [self orderOut:nil];
}

- (void)toggle:(id)sender {
    if (self.visible) {
        if (!self.settling && CACurrentMediaTime() >= self.holdUntil) [self closePanel];
        return;
    }
    CFTimeInterval began = CACurrentMediaTime();
    NSUInteger opening = ++self.openings;
    self.settling = YES;
    [self.body preparePanel:self footer:self.foot];
    [self place];
    [self.body scrollPoint:NSZeroPoint];
    self.anchor.state = NSControlStateValueOn;
    // The system ends its status-button highlight at mouse-up. The menu
    // remains open, so keep a separate, non-interactive selection behind it.
    NSStatusBarButton* button = self.anchor;
    button.wantsLayer = YES;
    CALayer* selection = [CALayer layer];
    selection.frame = NSInsetRect(button.bounds, 1, 1);
    selection.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
    selection.cornerRadius = 7;
    [button.effectiveAppearance performAsCurrentDrawingAppearance:^{
        selection.backgroundColor = [NSColor.labelColor colorWithAlphaComponent:0.16].CGColor;
    }];
    [button.layer insertSublayer:selection atIndex:0];
    self.selection = selection;
    [self makeKeyAndOrderFront:nil];
    __weak MDStatusPanel* weak = self;
    NSEventMask mouse = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
    self.outside = [NSEvent addGlobalMonitorForEventsMatchingMask:mouse
                                                          handler:^(NSEvent* event) {
                                                            // macOS can report a status item click globally
                                                            // before it reaches the button. Let toggle: close
                                                            // the panel once, or the button will reopen it.
                                                            MDStatusPanel* p = weak;
                                                            if (!p)
                                                                return;
                                                            if (event.type != NSEventTypeOtherMouseDown &&
                                                                NSPointInRect(NSEvent.mouseLocation, [p anchorFrame]))
                                                                return;
                                                            [p closePanel];
                                                          }];
    self.local =
        [NSEvent addLocalMonitorForEventsMatchingMask:mouse
                                              handler:^NSEvent*(NSEvent* event) {
                                                MDStatusPanel* p = weak;
                                                if (p && event.window != p && event.window != p.anchor.window)
                                                    [p closePanel];
                                                return event;
                                              }];
    // Two turns of the main queue put the panel on screen. When that was
    // slow, clicks queued meanwhile arrive just after it, so wait longer.
    dispatch_async(dispatch_get_main_queue(), ^{
        dispatch_async(dispatch_get_main_queue(), ^{
            MDStatusPanel* p = weak;
            if (!p || !p.settling || p.openings != opening) return;
            CFTimeInterval now = CACurrentMediaTime();
            p.holdUntil = now + (now - began > 0.5 ? 1 : 0.2);
            p.settling = NO;
        });
    });
}

// A single decoration in content coordinates follows the current target,
// including when input moves between keyboard, accounts and footer buttons.
- (void)selectButton:(NSButton*)button pressing:(BOOL)pressing {
    if (button == self.pointed && pressing == self.pressing && (button || !self.focus.opacity))
        return;
    NSInteger i = button ? [self.rows indexOfObjectIdenticalTo:button] : NSNotFound;
    self.cursor = i == NSNotFound ? -1 : i;
    NSButton* previous = self.pointed;
    self.pointed = button;
    self.pointedTag = button.tag;
    self.pointedAction = button.action;
    self.pressing = pressing;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    if (previous.image) previous.contentTintColor = NSColor.secondaryLabelColor;
    if (button.image) button.contentTintColor = NSColor.labelColor;
    CALayer* layer = self.focus;
    if (button) {
        if (self.keyboard && button.superview == self.body) [self.body scrollRectToVisible:button.frame];
        NSRect bounds = [button.superview convertRect:button.frame toView:self.contentView];
        layer.frame = button.superview == self.body ? NSIntersectionRect(bounds,self.scroll.frame) : bounds;
        layer.cornerRadius = self.cursor >= 0 ? 10 : 7;
        CGFloat alpha = pressing ? .10 : (self.dark ? .055 : .045);
        layer.backgroundColor = [NSColor colorWithWhite:self.dark && !pressing ? 1 : 0 alpha:alpha].CGColor;
    }
    layer.opacity = button ? 1 : 0;
    [CATransaction commit];
}

- (NSButton*)buttonAt:(NSPoint)point {
    for (NSView* group in @[self.body, self.foot]) {
        NSPoint p = [group convertPoint:point fromView:nil];
        if (!NSPointInRect(p,group.visibleRect)) continue;
        for (NSView* v in group.subviews.reverseObjectEnumerator)
            if ([v isKindOfClass:NSButton.class] && ((NSButton*)v).action && [(NSButton*)v isEnabled] && NSPointInRect(p, v.frame))
                return (NSButton*)v;
    }
    return nil;
}

- (void)spin:(NSButton*)button continuous:(BOOL)continuous {
    if (md_reduce_motion()) {
        [button.layer removeAnimationForKey:@"refresh"];
        return; // The footer already reads “Updating…” while polling.
    }
    CABasicAnimation* turn = [CABasicAnimation animationWithKeyPath:@"transform.rotation"];
    turn.fromValue = @0;
    turn.toValue = @(-2.0 * M_PI);
    turn.duration = 0.95;
    turn.repeatCount = continuous ? HUGE_VALF : 1;
    if (self.spinUntil > CACurrentMediaTime()) turn.timeOffset = .95 - (self.spinUntil - CACurrentMediaTime());
    [button.layer addAnimation:turn forKey:@"refresh"];
}

- (void)sendEvent:(NSEvent*)event {
    if (event.type == NSEventTypeScrollWheel) {
        self.keyboard = NO;
        [self selectButton:nil pressing:NO];
    }
    if (event.type == NSEventTypeKeyDown) {
        NSInteger n = self.rows.count;
        if ((event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand) {
            NSString* key = event.charactersIgnoringModifiers.lowercaseString;
            SEL action = [key isEqual:@"r"] ? @selector(refresh:) : [key isEqual:@","] ? @selector(settings:) :
                         [key isEqual:@"q"] ? @selector(quit:) : NULL;
            for (NSView* v in self.foot.subviews)
                if (action && [v isKindOfClass:NSButton.class] && ((NSButton*)v).action == action) {
                    [(NSButton*)v performClick:nil];
                    return;
                }
        }
        switch (event.keyCode) {
        case 53:
            [self closePanel];
            return;
        case 48: { // Tab includes the header and footer actions.
            NSMutableArray<NSButton*>* targets = [NSMutableArray array];
            for (NSView* group in @[self.body, self.foot])
                for (NSView* v in group.subviews)
                    if ([v isKindOfClass:NSButton.class] && ((NSButton*)v).action && [(NSButton*)v isEnabled])
                        [targets addObject:(NSButton*)v];
            NSInteger count = targets.count;
            if (!count) return;
            NSInteger current = self.pointed ? [targets indexOfObjectIdenticalTo:self.pointed] : NSNotFound;
            BOOL reverse = event.modifierFlags & NSEventModifierFlagShift;
            NSInteger next = current == NSNotFound ? (reverse ? count - 1 : 0) :
                             (current + (reverse ? count - 1 : 1)) % count;
            self.keyboard = YES;
            [self selectButton:targets[next] pressing:NO];
            return;
        }
        case 125:
        case 126: {
            if (!n) return;
            self.keyboard = YES;
            BOOL down = event.keyCode == 125;
            NSInteger row = self.cursor < 0 ? (down ? 0 : n - 1) : (self.cursor + (down ? 1 : n - 1)) % n;
            [self selectButton:self.rows[row] pressing:NO];
            return;
        }
        case 36:
        case 76:
            if (self.keyboard && self.pointed)
                [self.pointed performClick:nil];
            else
                [(self.cursor >= 0 && self.cursor < n ? self.rows[self.cursor] : self.openButton) performClick:nil];
            return;
        }
    }
    if (event.type == NSEventTypeMouseMoved || event.type == NSEventTypeLeftMouseDown) {
        self.keyboard = NO;
        BOOL down = event.type == NSEventTypeLeftMouseDown;
        NSButton* button = [self buttonAt:event.locationInWindow];
        [self selectButton:button pressing:down];
        if (down) {
            [self displayIfNeeded];
            [CATransaction flush];
            // NSButton can run a nested event loop until mouse-up. A chat
            // arriving mid-click must never repurpose the pressed button.
            self.trackingButton = YES;
            [super sendEvent:event];
            self.trackingButton = NO;
            if (self.visible) {
                [self.body preparePanel:self footer:self.foot];
                [self selectButton:[self buttonAt:self.mouseLocationOutsideOfEventStream] pressing:NO];
            }
            return;
        }
    }
    [super sendEvent:event];
}
- (void)mouseExited:(NSEvent*)event {
    if (!self.keyboard) [self selectButton:nil pressing:NO];
    [super mouseExited:event];
}

- (void)layoutPanel:(BOOL)spinning {
    // HeaderView has a flipped origin. Use its coordinate system for both
    // the hit targets and highlights. Keep decorations out of hit testing.
    NSView* root = self.contentView;
    if (!self.visible)
        self.scroll.frame = NSMakeRect(0, NSHeight(self.foot.frame), NSWidth(self.body.frame), NSHeight(self.body.frame));
    [self.foot setFrameOrigin:NSZeroPoint];
    if (!self.visible) [self setContentSize:NSMakeSize(NSWidth(self.body.frame),
                                    NSHeight(self.body.frame) + NSHeight(self.foot.frame))];
    self.dark = [[root.effectiveAppearance
        bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]]
        isEqualToString:NSAppearanceNameDarkAqua];
    root.layer.borderColor = [NSColor colorWithWhite:self.dark ? 1 : 0 alpha:0.14].CGColor;
    NSMutableArray* buttons = [NSMutableArray array];
    for (NSView* v in self.body.subviews) {
        if ([v isKindOfClass:NSButton.class] && (((NSButton*)v).action == @selector(profile:) || ((NSButton*)v).action == @selector(orca:)))
            [buttons addObject:v];
    }
    NSInteger focusedTag = self.pointedTag;
    SEL oldAction = self.pointedAction;
    BOOL hadRow = self.cursor >= 0;
    self.rows = buttons;
    for (NSView* v in self.foot.subviews) {
        if (![v isKindOfClass:NSButton.class])
            continue;
        NSButton* button = (NSButton*)v;
        if (button.action == @selector(open:)) self.openButton = button;
        if (!button.image) continue;
        [(NSButtonCell*)button.cell setHighlightsBy:NSNoCellMask];
        button.wantsLayer = YES;
        NSRect frame = button.frame;
        button.layer.anchorPoint = CGPointMake(.5, .5);
        button.layer.position = CGPointMake(NSMidX(frame), NSMidY(frame));
        if (button.action == @selector(refresh:)) {
            if (spinning || self.spinUntil > CACurrentMediaTime())
                [self spin:button continuous:spinning];
            else
                [button.layer removeAnimationForKey:@"refresh"];
        }
    }
    if (self.visible) {
        [self place];
        NSButton* next = nil;
        if (self.keyboard && hadRow) {
            for (NSButton* row in self.rows) if (row.action == oldAction && row.tag == focusedTag) next = row;
        } else if (self.keyboard && oldAction) {
            for (NSView* group in @[self.body, self.foot])
                for (NSView* v in group.subviews)
                    if ([v isKindOfClass:NSButton.class] && ((NSButton*)v).action && [(NSButton*)v isEnabled] && ((NSButton*)v).action == oldAction)
                        next = (NSButton*)v;
        } else if (!self.keyboard) next = [self buttonAt:self.mouseLocationOutsideOfEventStream];
        // The same button may have moved, changed action or changed rows.
        self.pointed = nil;
        [self selectButton:next pressing:NO];
    }
}
@end

static CALayer* decoration(NSView* parent, CGFloat radius) {
    parent.wantsLayer = YES;
    CALayer* layer = [CALayer layer];
    layer.cornerRadius = radius;
    layer.zPosition = 2;
    layer.opacity = 0;
    [parent.layer addSublayer:layer];
    return layer;
}

void* md_panel_create(NSStatusBarButton* button, NSView* body, NSView* footer) {
    MDStatusPanel* p = [[MDStatusPanel alloc]
        initWithContentRect:NSMakeRect(0, 0, 330, 100)
                  styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                    backing:NSBackingStoreBuffered
                      defer:NO];
    p.anchor = button;
    p.body = body;
    p.foot = footer;
    p.cursor = -1;
    p.releasedWhenClosed = NO;
    // A hidden launch (open -j) still delivers status item clicks. Let the
    // menu appear independently or it can take focus while staying invisible.
    p.canHide = NO;
    p.hidesOnDeactivate = NO;
    p.acceptsMouseMovedEvents = YES;
    p.level = NSPopUpMenuWindowLevel;
    p.collectionBehavior =
        NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    p.opaque = NO;
    p.backgroundColor = NSColor.clearColor;
    p.hasShadow = YES;
    NSView* root = p.contentView;
    root.wantsLayer = YES;
    root.layer.cornerRadius = 12;
    root.layer.borderWidth = 0.5;
    root.layer.masksToBounds = YES;
    p.scroll = [[NSScrollView alloc] initWithFrame:body.frame];
    p.scroll.drawsBackground = NO;
    p.scroll.borderType = NSNoBorder;
    p.scroll.verticalScrollElasticity = NSScrollElasticityNone;
    p.scroll.documentView = body;
    [root addSubview:p.scroll];
    [root addSubview:footer];
    p.focus = decoration(root, 10);
    [root addTrackingArea:[[NSTrackingArea alloc]
                              initWithRect:NSZeroRect
                                   options:NSTrackingInVisibleRect | NSTrackingActiveAlways |
                                           NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved
                                     owner:p
                                  userInfo:nil]];
    // The wrapper adds its own click interceptor even with no menu. Let
    // the native button handle clicks, accessibility presses and ⌥⌘M.
    for (NSView* v in button.subviews) {
        if ([v isKindOfClass:NSClassFromString(@"TaoTrayTarget")])
            v.hidden = YES;
    }
    button.target = p;
    button.action = @selector(toggle:);
    [button sendActionOn:NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown];
    return (__bridge_retained void*)p;
}
// Clip both selected ink and fill in the same coordinate space. The row of
// labels below the mask remains stationary and owns the accessible text.
void md_panel_desk(MDStatusPanel* panel, NSView* selection, NSRect frame) {
    if (!selection) {
        panel.hasDeskSelection = NO;
        return;
    }
    selection.accessibilityChildren = @[];
    selection.wantsLayer = YES;
    CALayer* mask = [CALayer layer];
    mask.backgroundColor = NSColor.blackColor.CGColor;
    mask.cornerRadius = 6;
    mask.frame = frame;
    selection.layer.mask = mask;
    CGFloat x = NSMinX(frame);
    if (panel.visible && panel.hasDeskSelection && x != panel.deskOrigin && !md_reduce_motion()) {
        CABasicAnimation* slide = [CABasicAnimation animationWithKeyPath:@"transform.translation.x"];
        slide.fromValue = @(panel.deskOrigin - x);
        slide.toValue = @0;
        slide.duration = .2;
        slide.timingFunction = [CAMediaTimingFunction functionWithControlPoints:.2 :.8 :.2 :1];
        [mask addAnimation:slide forKey:@"desk"];
    }
    panel.deskOrigin = x;
    panel.hasDeskSelection = YES;
}
@interface MDMenuPick : NSObject
@property int row;
- (void)pick:(NSMenuItem*)item;
@end
@implementation MDMenuPick
- (void)pick:(NSMenuItem*)item {
    self.row = (int)item.tag;
}
@end
int md_panel_mute_menu(NSButton* button) {
    MDMenuPick* pick = [MDMenuPick new];
    pick.row = -1;
    NSDateFormatter* time = [NSDateFormatter new];
    time.dateFormat = [NSDateFormatter dateFormatFromTemplate:@"j" options:0 locale:NSLocale.currentLocale];
    NSDate* eight = [NSCalendar.currentCalendar dateBySettingHour:8 minute:0 second:0 ofDate:NSDate.date options:0];
    NSArray<NSString*>* rows = @[ @"For 1 hour",
                                  [@"Until " stringByAppendingString:eight ? [time stringFromDate:eight] : @"morning"],
                                  @"Until I turn it back on" ];
    NSMenu* menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    [menu addItem:[NSMenuItem sectionHeaderWithTitle:@"Mute sounds"]];
    [rows enumerateObjectsUsingBlock:^(NSString* title, NSUInteger i, __unused BOOL* stop) {
        NSMenuItem* item = [[NSMenuItem alloc] initWithTitle:title action:@selector(pick:) keyEquivalent:@""];
        item.target = pick;
        item.tag = (NSInteger)i;
        [menu addItem:item];
    }];
    [menu popUpMenuPositioningItem:nil atLocation:NSMakePoint(0, NSHeight(button.bounds) + 4) inView:button];
    return pick.row;
}
void md_panel_spin(NSView* origin) {
    if (![origin.window isKindOfClass:MDStatusPanel.class]) return;
    MDStatusPanel* panel = (MDStatusPanel*)origin.window;
    panel.spinUntil = CACurrentMediaTime() + .95;
    for (NSView* v in panel.foot.subviews)
        if ([v isKindOfClass:NSButton.class] && ((NSButton*)v).action == @selector(refresh:))
            [panel spin:(NSButton*)v continuous:NO];
}
void md_panel_layout(MDStatusPanel* panel, bool spinning) { [panel layoutPanel:spinning]; }
void md_panel_close(NSView* origin) {
    if ([origin.window isKindOfClass:MDStatusPanel.class])
        [(MDStatusPanel*)origin.window closePanel];
}
void md_panel_detach(MDStatusPanel* panel) {
    [panel closePanel];
    panel.anchor.target = nil;
    panel.anchor.action = NULL;
}
