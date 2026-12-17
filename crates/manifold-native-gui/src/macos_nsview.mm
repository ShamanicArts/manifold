// Zero-WebView macOS NSView presenter for Manifold's egui PluginView.
// Embeds directly as a child NSView of a CLAP or VST3 host Cocoa window and
// blits premultiplied RGBA8 pixels via CoreGraphics — no WKWebView, no Metal/GL.

#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <vector>

struct ManifoldGui;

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
bool manifold_gui_frame(
    ManifoldGui *gui, double time_secs, bool force, uint8_t *out_rgba, size_t out_len);
size_t manifold_gui_take_outbound(ManifoldGui *gui, char *out_buf, size_t out_cap);
}

typedef void (*ManifoldTickFn)(void *ctx);

@interface ManifoldEmbeddedNSView : NSView
- (instancetype)initWithFrame:(NSRect)frame
                       tickFn:(ManifoldTickFn)tickFn
                      tickCtx:(void *)tickCtx;
- (BOOL)receiveLine:(const char *)line;
- (size_t)popOutboundInto:(char *)buf cap:(size_t)cap;
- (void)teardown;
@end

@implementation ManifoldEmbeddedNSView {
    ManifoldGui *_gui;
    std::vector<uint8_t> _rgba;
    uint32_t _pixelWidth;
    uint32_t _pixelHeight;
    NSTimer *_timer;
    NSTimeInterval _startTime;
    NSTrackingArea *_trackingArea;
    ManifoldTickFn _tickFn;
    void *_tickCtx;
}

- (instancetype)initWithFrame:(NSRect)frame
                       tickFn:(ManifoldTickFn)tickFn
                      tickCtx:(void *)tickCtx {
    self = [super initWithFrame:frame];
    if (!self) return nil;
    _tickFn = tickFn;
    _tickCtx = tickCtx;
    _startTime = [NSDate timeIntervalSinceReferenceDate];
    _pixelWidth = (uint32_t)std::max(320.0, std::round(frame.size.width));
    _pixelHeight = (uint32_t)std::max(160.0, std::round(frame.size.height));
    _rgba.assign((size_t)_pixelWidth * (size_t)_pixelHeight * 4, 0);
    _gui = manifold_gui_new(_pixelWidth, _pixelHeight, 1.0f);
    self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    return self;
}

- (void)teardown {
    [_timer invalidate];
    _timer = nil;
    _tickFn = nullptr;
    _tickCtx = nullptr;
    [self removeFromSuperview];
    if (_gui) {
        manifold_gui_free(_gui);
        _gui = nullptr;
    }
}

- (void)dealloc {
    [_timer invalidate];
    _timer = nil;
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

- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    [_timer invalidate];
    _timer = nil;
    if (self.window) {
        [self updateBackingSize];
        [self paintForce:YES];
        __weak ManifoldEmbeddedNSView *weakSelf = self;
        _timer = [NSTimer scheduledTimerWithTimeInterval:(1.0 / 30.0)
                                                 repeats:YES
                                                   block:^(NSTimer * _Nonnull timer) {
            (void)timer;
            [weakSelf onTimer];
        }];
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
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 0, true, [self modifiersFromEvent:event]);
    [self paintForce:YES];
}

- (void)mouseDragged:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_move(_gui, (float)p.x, (float)p.y);
    [self paintForce:YES];
}

- (void)mouseUp:(NSEvent *)event {
    if (!_gui) return;
    NSPoint p = [self localPoint:event];
    manifold_gui_pointer_button(
        _gui, (float)p.x, (float)p.y, 0, false, [self modifiersFromEvent:event]);
    [self paintForce:YES];
}

- (void)rightMouseDown:(NSEvent *)event {
    if (!_gui) return;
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

void manifold_macos_view_close(void *handle) {
    if (!handle) return;
    ManifoldEmbeddedNSView *view = (__bridge_transfer ManifoldEmbeddedNSView *)handle;
    [view teardown];
}

} // extern "C"
