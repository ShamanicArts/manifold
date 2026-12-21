// Zero-WebView macOS NSView presenter for Manifold's egui PluginView.
// Embeds directly as a child NSView of a CLAP or VST3 host Cocoa window,
// blits premultiplied RGBA8 pixels via CoreGraphics, forwards keyboard + focus
// events, and bridges NSAccessibility / VoiceOver via `accesskit_macos`.

#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <vector>

struct ManifoldGui;
struct MacosA11y;

typedef void (*ManifoldTickFn)(void *ctx);
typedef void (*ManifoldA11yActionFn)(void *ctx);

extern "C" {
ManifoldGui *manifold_gui_new(uint32_t width, uint32_t height, float scale);
void manifold_gui_free(ManifoldGui *gui);
int32_t manifold_gui_receive_line(ManifoldGui *gui, const char *line);
void manifold_gui_resize(ManifoldGui *gui, uint32_t width, uint32_t height, float scale);
void manifold_gui_pointer_move(ManifoldGui *gui, float x, float y);
void manifold_gui_pointer_gone(ManifoldGui *gui);
void manifold_gui_pointer_button(
    ManifoldGui *gui, float x, float y, int32_t button, bool pressed, uint32_t modifiers);
void manifold_gui_scroll(ManifoldGui *gui, float dx, float dy, uint32_t modifiers);
void manifold_gui_set_focus(ManifoldGui *gui, bool focused);
bool manifold_gui_wants_keyboard_input(const ManifoldGui *gui);
void manifold_gui_key(
    ManifoldGui *gui, uint32_t key_code, bool pressed, bool repeat, uint32_t modifiers);
void manifold_gui_text(ManifoldGui *gui, const char *text);
bool manifold_gui_frame(
    ManifoldGui *gui, double time_secs, bool force, uint8_t *out_rgba, size_t out_len);
size_t manifold_gui_take_outbound(ManifoldGui *gui, char *out_buf, size_t out_cap);

MacosA11y *manifold_macos_a11y_attach(
    void *nsview, ManifoldGui *gui, ManifoldA11yActionFn on_action, void *on_action_ctx);
void manifold_macos_a11y_update(MacosA11y *a11y, ManifoldGui *gui);
void manifold_macos_a11y_set_focus(MacosA11y *a11y, bool focused);
void manifold_macos_a11y_detach(MacosA11y *a11y);
}

static uint32_t manifold_translate_macos_keycode(uint16_t keyCode, NSString *chars) {
    switch (keyCode) {
        case 48: return 1;  // Tab
        case 36:
        case 76: return 2;  // Return / Enter
        case 49: return 3;  // Space
        case 53: return 4;  // Escape
        case 51: return 5;  // Backspace
        case 117: return 6; // Forward Delete
        case 123: return 7; // ArrowLeft
        case 124: return 8; // ArrowRight
        case 126: return 9; // ArrowUp
        case 125: return 10; // ArrowDown
        case 115: return 11; // Home
        case 119: return 12; // End
        case 116: return 13; // PageUp
        case 121: return 14; // PageDown
        case 41: return 15;  // Semicolon
        default: break;
    }
    if (chars && chars.length > 0) {
        unichar ch = [chars characterAtIndex:0];
        if (ch >= 'a' && ch <= 'z') return (uint32_t)(ch - 'a' + 65);
        if (ch >= 'A' && ch <= 'Z') return (uint32_t)ch;
        if (ch >= '0' && ch <= '9') return (uint32_t)ch;
    }
    return 0;
}

@interface ManifoldEmbeddedNSView : NSView
- (instancetype)initWithFrame:(NSRect)frame
                       tickFn:(ManifoldTickFn)tickFn
                      tickCtx:(void *)tickCtx;
- (BOOL)receiveLine:(const char *)line;
- (size_t)popOutboundInto:(char *)buf cap:(size_t)cap;
- (void)handleAccessibilityAction;
- (void)teardown;
@end

static void manifold_macos_a11y_action_trampoline(void *ctx) {
    if (!ctx) return;
    ManifoldEmbeddedNSView *view = (__bridge ManifoldEmbeddedNSView *)ctx;
    if ([NSThread isMainThread]) {
        [view handleAccessibilityAction];
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            [view handleAccessibilityAction];
        });
    }
}

@implementation ManifoldEmbeddedNSView {
    ManifoldGui *_gui;
    MacosA11y *_a11y;
    std::vector<uint8_t> _rgba;
    uint32_t _pixelWidth;
    uint32_t _pixelHeight;
    NSTimer *_timer;
    NSTimeInterval _startTime;
    NSTrackingArea *_trackingArea;
    ManifoldTickFn _tickFn;
    void *_tickCtx;
    NSWindow *_observedWindow;
}

- (instancetype)initWithFrame:(NSRect)frame
                       tickFn:(ManifoldTickFn)tickFn
                      tickCtx:(void *)tickCtx {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    _tickFn = tickFn;
    _tickCtx = tickCtx;
    _a11y = nullptr;
    _observedWindow = nil;
    _startTime = [NSDate timeIntervalSinceReferenceDate];
    _pixelWidth = (uint32_t)std::max(320.0, std::round(frame.size.width));
    _pixelHeight = (uint32_t)std::max(160.0, std::round(frame.size.height));
    _rgba.assign((size_t)_pixelWidth * (size_t)_pixelHeight * 4, 0);
    _gui = manifold_gui_new(_pixelWidth, _pixelHeight, 1.0f);
    manifold_gui_set_focus(_gui, false);
    self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    return self;
}

- (void)detachAccessibility {
    if (_a11y) {
        manifold_macos_a11y_detach(_a11y);
        _a11y = nullptr;
    }
}

- (void)unobserveWindow {
    if (_observedWindow) {
        [[NSNotificationCenter defaultCenter] removeObserver:self
                                                        name:NSWindowDidBecomeKeyNotification
                                                      object:_observedWindow];
        [[NSNotificationCenter defaultCenter] removeObserver:self
                                                        name:NSWindowDidResignKeyNotification
                                                      object:_observedWindow];
        _observedWindow = nil;
    }
}

- (void)teardown {
    [_timer invalidate];
    _timer = nil;
    _tickFn = nullptr;
    _tickCtx = nullptr;
    [self unobserveWindow];
    // Detach SubclassingAdapter BEFORE removing from superview or freeing _gui.
    [self detachAccessibility];
    [self removeFromSuperview];
    if (_gui) {
        manifold_gui_free(_gui);
        _gui = nullptr;
    }
}

- (void)dealloc {
    [_timer invalidate];
    _timer = nil;
    [self unobserveWindow];
    [self detachAccessibility];
    if (_gui) {
        manifold_gui_free(_gui);
        _gui = nullptr;
    }
}

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (BOOL)canBecomeKeyView {
    return YES;
}

- (void)syncFocusStateWithFirstResponder:(BOOL)isFirstResponder {
    if (!_gui) return;
    BOOL isFocused = (self.window != nil)
        && self.window.isKeyWindow
        && isFirstResponder;
    manifold_gui_set_focus(_gui, isFocused ? true : false);
    [self paintForce:YES];
    if (_a11y) {
        manifold_macos_a11y_set_focus(_a11y, isFocused ? true : false);
    }
}

- (void)syncFocusState {
    [self syncFocusStateWithFirstResponder:(self.window != nil && self.window.firstResponder == self)];
}

- (BOOL)becomeFirstResponder {
    BOOL ok = [super becomeFirstResponder];
    if (ok) {
        // AppKit invokes becomeFirstResponder BEFORE updating window.firstResponder.
        [self syncFocusStateWithFirstResponder:YES];
    }
    return ok;
}

- (BOOL)resignFirstResponder {
    BOOL ok = [super resignFirstResponder];
    if (ok) {
        // AppKit invokes resignFirstResponder BEFORE clearing window.firstResponder.
        [self syncFocusStateWithFirstResponder:NO];
    }
    return ok;
}

- (void)onWindowKeyChanged:(NSNotification *)note {
    (void)note;
    [self syncFocusState];
}

- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    [_timer invalidate];
    _timer = nil;
    [self unobserveWindow];
    if (self.window) {
        _observedWindow = self.window;
        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(onWindowKeyChanged:)
                                                     name:NSWindowDidBecomeKeyNotification
                                                   object:_observedWindow];
        [[NSNotificationCenter defaultCenter] addObserver:self
                                                 selector:@selector(onWindowKeyChanged:)
                                                     name:NSWindowDidResignKeyNotification
                                                   object:_observedWindow];
        [self updateBackingSize];
        if (!_a11y && _gui) {
            _a11y = manifold_macos_a11y_attach(
                (__bridge void *)self,
                _gui,
                manifold_macos_a11y_action_trampoline,
                (__bridge void *)self);
        }
        [self paintForce:YES];
        [self syncFocusState];
        __weak ManifoldEmbeddedNSView *weakSelf = self;
        _timer = [NSTimer timerWithTimeInterval:(1.0 / 30.0)
                                        repeats:YES
                                          block:^(NSTimer * _Nonnull timer) {
            (void)timer;
            [weakSelf onTimer];
        }];
        [[NSRunLoop mainRunLoop] addTimer:_timer forMode:NSRunLoopCommonModes];
    } else {
        [self detachAccessibility];
    }
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_trackingArea) {
        [self removeTrackingArea:_trackingArea];
    }
    NSTrackingAreaOptions opts = NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited |
                                 NSTrackingActiveAlways | NSTrackingInVisibleRect;
    _trackingArea = [[NSTrackingArea alloc] initWithRect:self.bounds
                                                 options:opts
                                                   owner:self
                                                userInfo:nil];
    [self addTrackingArea:_trackingArea];
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [self updateBackingSize];
}

- (void)updateBackingSize {
    if (!_gui) return;
    CGFloat scale = self.window ? self.window.backingScaleFactor : 1.0;
    if (scale < 1.0) scale = 1.0;
    uint32_t w = (uint32_t)std::max(320.0, std::round(self.bounds.size.width * scale));
    uint32_t h = (uint32_t)std::max(160.0, std::round(self.bounds.size.height * scale));
    if (w != _pixelWidth || h != _pixelHeight) {
        _pixelWidth = w;
        _pixelHeight = h;
        _rgba.assign((size_t)_pixelWidth * (size_t)_pixelHeight * 4, 0);
    }
    manifold_gui_resize(_gui, _pixelWidth, _pixelHeight, (float)scale);
}

- (uint32_t)modifiersFromEvent:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags;
    uint32_t bits = 0;
    if (flags & NSEventModifierFlagShift) bits |= 1;
    if (flags & NSEventModifierFlagControl) bits |= 2;
    if (flags & NSEventModifierFlagOption) bits |= 4;
    if (flags & NSEventModifierFlagCommand) bits |= 8;
    return bits;
}

- (NSPoint)localPoint:(NSEvent *)event {
    return [self convertPoint:event.locationInWindow fromView:nil];
}

- (void)mouseMoved:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_move(_gui, (float)p.x, (float)p.y);
    [self paintForce:NO];
}

- (void)mouseExited:(NSEvent *)event {
    (void)event;
    if (!_gui) return;
    manifold_gui_pointer_gone(_gui);
    [self paintForce:NO];
}

- (void)mouseDown:(NSEvent *)event {
    if (!_gui) return;
    if (self.window && self.window.firstResponder != self) {
        [self.window makeFirstResponder:self];
    }
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 0, true, [self modifiersFromEvent:event]);
    [self paintForce:YES];
    if (_tickFn) {
        _tickFn(_tickCtx);
    }
}

- (void)mouseDragged:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_move(_gui, (float)p.x, (float)p.y);
    [self paintForce:YES];
    if (_tickFn) {
        _tickFn(_tickCtx);
    }
}

- (void)mouseUp:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 0, false, [self modifiersFromEvent:event]);
    [self paintForce:YES];
    if (_tickFn) {
        _tickFn(_tickCtx);
    }
}

- (void)rightMouseDown:(NSEvent *)event {
    if (!_gui) return;
    if (self.window && self.window.firstResponder != self) {
        [self.window makeFirstResponder:self];
    }
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 1, true, [self modifiersFromEvent:event]);
    [self paintForce:YES];
}

- (void)rightMouseUp:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 1, false, [self modifiersFromEvent:event]);
    [self paintForce:YES];
}

- (void)scrollWheel:(NSEvent *)event {
    if (!_gui) return;
    manifold_gui_scroll(
        _gui,
        (float)event.scrollingDeltaX,
        (float)event.scrollingDeltaY,
        [self modifiersFromEvent:event]);
    [self paintForce:YES];
}

- (void)keyDown:(NSEvent *)event {
    if (!_gui) return;
    uint32_t mods = [self modifiersFromEvent:event];
    uint32_t code = manifold_translate_macos_keycode(event.keyCode, event.charactersIgnoringModifiers);
    if (code != 0) {
        manifold_gui_key(_gui, code, true, event.isARepeat ? true : false, mods);
    }
    NSString *chars = event.characters;
    if (chars && chars.length > 0 && !(mods & (2 | 8))) {
        unichar ch = [chars characterAtIndex:0];
        if (ch >= 0x20 && ch < 0x7F) {
            const char *utf8 = chars.UTF8String;
            if (utf8) {
                manifold_gui_text(_gui, utf8);
            }
        }
    }
    [self paintForce:YES];
    if (_tickFn) {
        _tickFn(_tickCtx);
    }
}

- (void)keyUp:(NSEvent *)event {
    if (!_gui) return;
    uint32_t mods = [self modifiersFromEvent:event];
    uint32_t code = manifold_translate_macos_keycode(event.keyCode, event.charactersIgnoringModifiers);
    if (code != 0) {
        manifold_gui_key(_gui, code, false, false, mods);
        [self paintForce:YES];
        if (_tickFn) {
            _tickFn(_tickCtx);
        }
    }
}

- (void)handleAccessibilityAction {
    if (!_gui) return;
    // Defer paint + AccessKit tree update to the next main-queue turn so
    // `accesskit_macos::Context::do_action` finishes and releases its internal
    // RefCell borrow before `manifold_macos_a11y_update` runs.
    __weak ManifoldEmbeddedNSView *weakSelf = self;
    dispatch_async(dispatch_get_main_queue(), ^{
        ManifoldEmbeddedNSView *strongSelf = weakSelf;
        if (!strongSelf || !strongSelf->_gui) return;
        [strongSelf paintForce:YES];
        if (strongSelf->_tickFn) {
            strongSelf->_tickFn(strongSelf->_tickCtx);
        }
    });
}

- (void)setHostFocus:(BOOL)focused {
    if (!_gui) return;
    if (focused && self.window && self.window.firstResponder != self) {
        [self.window makeFirstResponder:self];
    } else if (!focused) {
        [self syncFocusStateWithFirstResponder:NO];
    }
}

- (BOOL)handleHostKeyCode:(uint32_t)keyCode
              unicodeChar:(uint32_t)unicodeCh
                  pressed:(BOOL)pressed
                modifiers:(uint32_t)mods {
    if (!_gui) return NO;
    NSEventModifierFlags liveFlags = [NSEvent modifierFlags];
    if (liveFlags & NSEventModifierFlagShift) mods |= 1;
    if (liveFlags & NSEventModifierFlagControl) mods |= 2;
    if (liveFlags & NSEventModifierFlagOption) mods |= 4;
    if (liveFlags & NSEventModifierFlagCommand) mods |= 8;
    // Leave Option/Alt chords to macOS / the DAW.
    if (mods & 4) return NO;
    bool hasCmd = (mods & (2 | 8)) != 0;
    bool isNavKey = (keyCode >= 1 && keyCode <= 14) && !hasCmd;
    bool wantsText = manifold_gui_wants_keyboard_input(_gui);
    if (!isNavKey && !wantsText) return NO;
    if (pressed && self.window && self.window.firstResponder != self) {
        [self.window makeFirstResponder:self];
    }
    bool delivered = false;
    if (keyCode != 0) {
        manifold_gui_key(_gui, keyCode, pressed ? true : false, false, mods);
        delivered = true;
    }
    if (pressed && wantsText && !hasCmd && unicodeCh >= 0x20 && unicodeCh < 0x7F) {
        char utf8[2] = {(char)unicodeCh, 0};
        manifold_gui_text(_gui, utf8);
        delivered = true;
    }
    if (delivered) {
        [self paintForce:YES];
    }
    return delivered ? YES : NO;
}

- (BOOL)receiveLine:(const char *)line {
    if (!_gui || !line) return NO;
    int32_t res = manifold_gui_receive_line(_gui, line);
    if (res > 0) {
        [self paintForce:NO];
    }
    return res >= 0;
}

- (size_t)popOutboundInto:(char *)buf cap:(size_t)cap {
    if (!_gui) return 0;
    return manifold_gui_take_outbound(_gui, buf, cap);
}

- (void)onTimer {
    [self paintForce:NO];
    if (_tickFn) {
        _tickFn(_tickCtx);
    }
}

- (void)paintForce:(BOOL)force {
    if (!_gui || _rgba.empty()) return;
    NSTimeInterval now = [NSDate timeIntervalSinceReferenceDate] - _startTime;
    if (manifold_gui_frame(_gui, now, force ? true : false, _rgba.data(), _rgba.size())) {
        if (_a11y) {
            manifold_macos_a11y_update(_a11y, _gui);
        }
        [self setNeedsDisplay:YES];
    }
}

- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    if (_rgba.empty() || _pixelWidth == 0 || _pixelHeight == 0) return;

    CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
    if (!ctx) return;

    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGDataProviderRef provider = CGDataProviderCreateWithData(
        nullptr, _rgba.data(), _rgba.size(), nullptr);
    CGImageRef img = CGImageCreate(
        _pixelWidth,
        _pixelHeight,
        8,
        32,
        (size_t)_pixelWidth * 4,
        cs,
        (CGBitmapInfo)(kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast),
        provider,
        nullptr,
        false,
        kCGRenderingIntentDefault);

    if (img) {
        CGContextSaveGState(ctx);
        CGContextTranslateCTM(ctx, 0.0, self.bounds.size.height);
        CGContextScaleCTM(ctx, 1.0, -1.0);
        CGContextDrawImage(ctx, self.bounds, img);
        CGContextRestoreGState(ctx);
        CGImageRelease(img);
    }
    CGDataProviderRelease(provider);
    CGColorSpaceRelease(cs);
}

@end

extern "C" {

void *manifold_macos_view_open(
    void *parent_nsview,
    uint32_t width,
    uint32_t height,
    ManifoldTickFn tick_fn,
    void *tick_ctx) {
    if (!parent_nsview) return nullptr;
    NSView *parent = (__bridge NSView *)parent_nsview;
    NSRect frame = parent.bounds;
    if (frame.size.width < 1.0 || frame.size.height < 1.0) {
        frame = NSMakeRect(0, 0, width > 0 ? width : 560, height > 0 ? height : 380);
    }
    ManifoldEmbeddedNSView *view =
        [[ManifoldEmbeddedNSView alloc] initWithFrame:frame tickFn:tick_fn tickCtx:tick_ctx];
    if (!view) return nullptr;
    [parent addSubview:view];
    return (__bridge_retained void *)view;
}

bool manifold_macos_view_send(void *handle, const char *line) {
    if (!handle || !line) return false;
    ManifoldEmbeddedNSView *view = (__bridge ManifoldEmbeddedNSView *)handle;
    return [view receiveLine:line] ? true : false;
}

size_t manifold_macos_view_poll_one(void *handle, char *out_buf, size_t out_cap) {
    if (!handle || !out_buf || out_cap < 2) return 0;
    ManifoldEmbeddedNSView *view = (__bridge ManifoldEmbeddedNSView *)handle;
    return [view popOutboundInto:out_buf cap:out_cap];
}

void manifold_macos_view_set_focus(void *handle, bool focused) {
    if (!handle) return;
    ManifoldEmbeddedNSView *view = (__bridge ManifoldEmbeddedNSView *)handle;
    [view setHostFocus:focused ? YES : NO];
}

bool manifold_macos_view_handle_host_key(
    void *handle,
    uint32_t key_code,
    uint32_t unicode_ch,
    bool pressed,
    uint32_t modifiers) {
    if (!handle) return false;
    ManifoldEmbeddedNSView *view = (__bridge ManifoldEmbeddedNSView *)handle;
    return [view handleHostKeyCode:key_code
                       unicodeChar:unicode_ch
                           pressed:pressed ? YES : NO
                         modifiers:modifiers]
        ? true
        : false;
}

void manifold_macos_view_close(void *handle) {
    if (!handle) return;
    ManifoldEmbeddedNSView *view = (__bridge_transfer ManifoldEmbeddedNSView *)handle;
    [view teardown];
}

// Live macOS Cocoa + NSAccessibility self-verification harness called by
// `examples/a11y_host.rs` on macOS. Creates a real NSWindow + embedded
// ManifoldEmbeddedNSView, walks live NSAccessibility children/roles/values/
// frames, invokes real AX actions (`setAccessibilityValue:` + `accessibilityPerformPress`),
// dispatches real `keyDown:` events, and returns 0 iff all checks pass.
struct AxWalkState {
    __strong id driveSlider = nil;
    __strong id syncCheckbox = nil;
    bool foundGroup = false;
    bool foundCombo = false;
    bool foundTab = false;
    int nodeCount = 0;
};

static void walk_ax_tree(id elem, int depth, AxWalkState &st) {
    if (!elem || depth > 12) return;
    st.nodeCount++;
    NSString *role = [elem respondsToSelector:@selector(accessibilityRole)]
        ? [elem accessibilityRole] : @"";
    NSString *title = [elem respondsToSelector:@selector(accessibilityTitle)]
        ? [elem accessibilityTitle] : nil;
    NSString *label = [elem respondsToSelector:@selector(accessibilityLabel)]
        ? [elem accessibilityLabel] : nil;
    NSString *name = (title && title.length > 0) ? title : (label ? label : @"");
    id val = [elem respondsToSelector:@selector(accessibilityValue)]
        ? [elem accessibilityValue] : nil;
    NSRect fr = [elem respondsToSelector:@selector(accessibilityFrame)]
        ? [elem accessibilityFrame] : NSZeroRect;

    if (name.length > 0 || [role isEqualToString:NSAccessibilitySliderRole]) {
        fprintf(stdout,
            "AX_NODE depth=%d role=%s name=\"%s\" value=\"%s\" frame=(%.1f,%.1f,%.1f,%.1f)\n",
            depth,
            role ? role.UTF8String : "",
            name.UTF8String,
            val ? [[val description] UTF8String] : "",
            fr.origin.x, fr.origin.y, fr.size.width, fr.size.height);
    }
    if ([role isEqualToString:NSAccessibilitySliderRole] && [name isEqualToString:@"Drive"]) {
        st.driveSlider = elem;
    }
    if ([role isEqualToString:NSAccessibilityCheckBoxRole] && [name isEqualToString:@"Host Sync"]) {
        st.syncCheckbox = elem;
    }
    if ([role isEqualToString:NSAccessibilityGroupRole] && [name isEqualToString:@"Tone Controls"]) {
        st.foundGroup = true;
    }
    if (([role isEqualToString:NSAccessibilityComboBoxRole] ||
         [role isEqualToString:NSAccessibilityPopUpButtonRole]) &&
        ([name isEqualToString:@"Mode"] || [name isEqualToString:@"Factory Preset"])) {
        st.foundCombo = true;
    }
    if ([role isEqualToString:NSAccessibilityRadioButtonRole] && [name isEqualToString:@"Tone"]) {
        st.foundTab = true;
    }
    if ([elem respondsToSelector:@selector(accessibilityChildren)]) {
        NSArray *children = [elem accessibilityChildren];
        for (id child in children) {
            walk_ax_tree(child, depth + 1, st);
        }
    }
}

@interface ManifoldSelftestWindow : NSWindow
@property(nonatomic, assign) BOOL simulatedKeyWindow;
@end

@implementation ManifoldSelftestWindow
- (BOOL)canBecomeKeyWindow {
    return YES;
}
- (BOOL)isKeyWindow {
    return _simulatedKeyWindow;
}
@end

int manifold_macos_run_a11y_selftest(const char *state_json) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];

        NSRect winRect = NSMakeRect(120, 90, 760, 520);
        ManifoldSelftestWindow *win = [[ManifoldSelftestWindow alloc]
            initWithContentRect:winRect
                      styleMask:(NSWindowStyleMaskTitled | NSWindowStyleMaskClosable)
                        backing:NSBackingStoreBuffered
                          defer:NO];
        win.simulatedKeyWindow = YES;
        [win setTitle:@"Manifold A11y Host Parent"];
        [win orderFrontRegardless];

        NSView *parent = win.contentView;
        ManifoldEmbeddedNSView *view =
            [[ManifoldEmbeddedNSView alloc] initWithFrame:parent.bounds tickFn:nullptr tickCtx:nullptr];
        [parent addSubview:view];
        [view receiveLine:state_json];
        [view receiveLine:"{\"kind\":\"show\"}"];
        [win makeFirstResponder:view];
        [view paintForce:YES];

        // Drain initial editor-ready
        char buf[4096];
        while ([view popOutboundInto:buf cap:sizeof(buf)] > 0) {}

        AxWalkState st;
        NSArray *topChildren = [view accessibilityChildren];
        for (id child in topChildren) {
            walk_ax_tree(child, 0, st);
        }
        id driveSlider = st.driveSlider;
        id syncCheckbox = st.syncCheckbox;
        bool foundGroup = st.foundGroup;
        bool foundCombo = st.foundCombo;
        bool foundTab = st.foundTab;
        int nodeCount = st.nodeCount;
        fprintf(stdout, "AX_SUMMARY nodes=%d drive=%d sync=%d group=%d combo=%d tab=%d\n",
            nodeCount, driveSlider != nil, syncCheckbox != nil, foundGroup, foundCombo, foundTab);

        bool driveRectOk = false;
        if (driveSlider && [driveSlider respondsToSelector:@selector(accessibilityFrame)]) {
            NSRect df = [driveSlider accessibilityFrame];
            NSRect wf = win.frame;
            driveRectOk = df.size.width > 20.0 && df.size.height > 10.0
                && df.origin.x >= wf.origin.x - 2.0
                && df.origin.y >= wf.origin.y - 2.0
                && NSMaxX(df) <= NSMaxX(wf) + 2.0
                && NSMaxY(df) <= NSMaxY(wf) + 2.0;
            fprintf(stdout, "AX_DRIVE_RECT_OK=%d win=(%.1f,%.1f,%.1f,%.1f) drive=(%.1f,%.1f,%.1f,%.1f)\n",
                driveRectOk,
                wf.origin.x, wf.origin.y, wf.size.width, wf.size.height,
                df.origin.x, df.origin.y, df.size.width, df.size.height);
        }

        // Invoke real NSAccessibility SetValue on Drive slider (1.5 / 2.0 = 0.75 normalized).
        bool sawDriveBegin = false;
        bool sawDriveVal = false;
        bool sawDriveEnd = false;
        bool sawDriveAxUpdated = false;
        if (driveSlider && [driveSlider respondsToSelector:@selector(setAccessibilityValue:)]) {
            [driveSlider setAccessibilityValue:@(1.5)];
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            [view paintForce:YES];
            while ([view popOutboundInto:buf cap:sizeof(buf)] > 0) {
                fprintf(stdout, "OUTBOUND %s\n", buf);
                if (strstr(buf, "\"kind\":\"gesture-begin\"") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawDriveBegin = true;
                }
                if (strstr(buf, "\"value\":0.75") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawDriveVal = true;
                }
                if (strstr(buf, "\"kind\":\"gesture-end\"") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawDriveEnd = true;
                }
            }
            if ([driveSlider respondsToSelector:@selector(accessibilityValue)]) {
                id afterVal = [driveSlider accessibilityValue];
                const char *afterStr = afterVal ? [[afterVal description] UTF8String] : "";
                fprintf(stdout, "AX_DRIVE_VALUE_AFTER=%s\n", afterStr);
                sawDriveAxUpdated = strstr(afterStr, "1.5") != nullptr;
            }
        }
        bool sawDriveGesture = sawDriveBegin && sawDriveVal && sawDriveEnd && sawDriveAxUpdated;

        // Invoke real NSAccessibility Press on Host Sync checkbox.
        bool sawSyncGesture = false;
        if (syncCheckbox && [syncCheckbox respondsToSelector:@selector(accessibilityPerformPress)]) {
            [syncCheckbox accessibilityPerformPress];
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            [view paintForce:YES];
            while ([view popOutboundInto:buf cap:sizeof(buf)] > 0) {
                fprintf(stdout, "OUTBOUND %s\n", buf);
                if (strstr(buf, "2000003") != nullptr && strstr(buf, "\"value\":1.0") != nullptr) {
                    sawSyncGesture = true;
                }
            }
        }

        // Exercise real focus transitions (become -> focus Drive -> ArrowRight keyDown -> resign)
        // and prove BOTH that focus transitions work cleanly (not inverted) AND that keyDown:
        // emits an actual outbound parameter increment gesture.
        [win makeFirstResponder:nil];
        [win makeFirstResponder:view];
        bool axFocusedAfterBecome = false;
        bool axUnfocusedAfterResign = false;
        bool sawKeyDownBegin = false;
        bool sawKeyDownParam = false;
        bool sawKeyDownEnd = false;
        if (driveSlider && [driveSlider respondsToSelector:@selector(setAccessibilityFocused:)]) {
            [driveSlider setAccessibilityFocused:YES];
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            [view paintForce:YES];
            if ([driveSlider respondsToSelector:@selector(isAccessibilityFocused)]) {
                axFocusedAfterBecome = [driveSlider isAccessibilityFocused] ? true : false;
            }
            while ([view popOutboundInto:buf cap:sizeof(buf)] > 0) {}

            NSEvent *rightEv = [NSEvent keyEventWithType:NSEventTypeKeyDown
                                                location:NSZeroPoint
                                           modifierFlags:0
                                               timestamp:0
                                            windowNumber:win.windowNumber
                                                 context:nil
                                              characters:@""
                             charactersIgnoringModifiers:@""
                                               isARepeat:NO
                                                 keyCode:124];
            [view keyDown:rightEv];
            [view paintForce:YES];
            while ([view popOutboundInto:buf cap:sizeof(buf)] > 0) {
                fprintf(stdout, "OUTBOUND_KEY %s\n", buf);
                if (strstr(buf, "\"kind\":\"gesture-begin\"") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawKeyDownBegin = true;
                }
                if (strstr(buf, "\"kind\":\"parameter\"") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawKeyDownParam = true;
                }
                if (strstr(buf, "\"kind\":\"gesture-end\"") != nullptr && strstr(buf, "2000001") != nullptr) {
                    sawKeyDownEnd = true;
                }
            }
            [win makeFirstResponder:nil];
            [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            if ([driveSlider respondsToSelector:@selector(isAccessibilityFocused)]) {
                axUnfocusedAfterResign = ![driveSlider isAccessibilityFocused];
            }
        }
        bool focusTransitionsOk = axFocusedAfterBecome && axUnfocusedAfterResign;
        bool sawKeyDownGesture = sawKeyDownBegin && sawKeyDownParam && sawKeyDownEnd;
        fprintf(stdout, "COCOA_FOCUS_TRANSITIONS_OK=%d (become=%d resign=%d)\n",
            focusTransitionsOk ? 1 : 0, axFocusedAfterBecome ? 1 : 0, axUnfocusedAfterResign ? 1 : 0);
        fprintf(stdout, "COCOA_KEYDOWN_OK=%d\n", sawKeyDownGesture ? 1 : 0);
        fflush(stdout);

        [view teardown];
        [win close];

        return (driveSlider != nil && syncCheckbox != nil && foundGroup && foundCombo
                && foundTab && driveRectOk && sawDriveGesture && sawSyncGesture
                && focusTransitionsOk && sawKeyDownGesture) ? 0 : 1;
    }
}

} // extern "C"
