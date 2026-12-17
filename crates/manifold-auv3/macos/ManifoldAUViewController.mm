#import "ManifoldAUViewController.h"
#import "ManifoldAUAudioUnit.h"

#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <vector>

@interface ManifoldNativeCanvasView : NSView
- (instancetype)initWithAudioUnit:(ManifoldAUAudioUnit *)audioUnit;
@end

@implementation ManifoldNativeCanvasView {
    __weak ManifoldAUAudioUnit *_audioUnit;
    ManifoldAuv3View *_nativeView;
    std::vector<uint8_t> _rgba;
    uint32_t _pixelWidth;
    uint32_t _pixelHeight;
    NSTimer *_timer;
    NSTimeInterval _startTime;
    NSTrackingArea *_trackingArea;
}

- (instancetype)initWithAudioUnit:(ManifoldAUAudioUnit *)audioUnit {
    self = [super initWithFrame:NSMakeRect(0, 0, 560, 380)];
    if (!self) return nil;
    _audioUnit = audioUnit;
    _startTime = [NSDate timeIntervalSinceReferenceDate];
    _pixelWidth = 560;
    _pixelHeight = 380;
    _rgba.assign(_pixelWidth * _pixelHeight * 4, 0);

    if (audioUnit.engineHandle) {
        _nativeView = manifold_auv3_view_new(audioUnit.engineHandle, _pixelWidth, _pixelHeight, 1.0f);
        uint32_t prefW = 560, prefH = 380;
        if (_nativeView && manifold_auv3_view_preferred_size(_nativeView, &prefW, &prefH)) {
            [self setFrameSize:NSMakeSize(prefW, prefH)];
        }
    }
    return self;
}

- (void)dealloc {
    [_timer invalidate];
    _timer = nil;
    if (_nativeView) {
        manifold_auv3_view_free(_nativeView);
        _nativeView = nullptr;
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
        [self paintFrameForce:YES];
        __weak ManifoldNativeCanvasView *weakSelf = self;
        _timer = [NSTimer scheduledTimerWithTimeInterval:(1.0 / 30.0)
                                                 repeats:YES
                                                   block:^(NSTimer * _Nonnull timer) {
            (void)timer;
            [weakSelf tick];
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
    if (!_nativeView) return;
    CGFloat scale = self.window ? self.window.backingScaleFactor : 1.0;
    if (scale < 1.0) scale = 1.0;
    uint32_t w = (uint32_t)std::max(320.0, std::round(self.bounds.size.width * scale));
    uint32_t h = (uint32_t)std::max(160.0, std::round(self.bounds.size.height * scale));
    if (w != _pixelWidth || h != _pixelHeight) {
        _pixelWidth = w;
        _pixelHeight = h;
        _rgba.assign((size_t)_pixelWidth * (size_t)_pixelHeight * 4, 0);
    }
    manifold_auv3_view_resize(_nativeView, _pixelWidth, _pixelHeight, (float)scale);
}

- (uint32_t)modifierBitsFromEvent:(NSEvent *)event {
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
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_move(_nativeView, (float)p.x, (float)p.y);
    [self paintFrameForce:NO];
}

- (void)mouseExited:(NSEvent *)event {
    (void)event;
    if (!_nativeView) return;
    manifold_auv3_view_pointer_gone(_nativeView);
    [self paintFrameForce:NO];
}

- (void)mouseDown:(NSEvent *)event {
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_button(
        _nativeView, (float)p.x, (float)p.y, 0, true, [self modifierBitsFromEvent:event]);
    [self paintFrameForce:YES];
}

- (void)mouseDragged:(NSEvent *)event {
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_move(_nativeView, (float)p.x, (float)p.y);
    [self paintFrameForce:YES];
}

- (void)mouseUp:(NSEvent *)event {
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_button(
        _nativeView, (float)p.x, (float)p.y, 0, false, [self modifierBitsFromEvent:event]);
    [self paintFrameForce:YES];
}

- (void)rightMouseDown:(NSEvent *)event {
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_button(
        _nativeView, (float)p.x, (float)p.y, 1, true, [self modifierBitsFromEvent:event]);
    [self paintFrameForce:YES];
}

- (void)rightMouseUp:(NSEvent *)event {
    if (!_nativeView) return;
    NSPoint p = [self localPoint:event];
    manifold_auv3_view_pointer_button(
        _nativeView, (float)p.x, (float)p.y, 1, false, [self modifierBitsFromEvent:event]);
    [self paintFrameForce:YES];
}

- (void)scrollWheel:(NSEvent *)event {
    if (!_nativeView) return;
    manifold_auv3_view_scroll(
        _nativeView,
        (float)event.scrollingDeltaX,
        (float)event.scrollingDeltaY,
        [self modifierBitsFromEvent:event]);
    [self paintFrameForce:YES];
}

- (void)tick {
    ManifoldAUAudioUnit *au = _audioUnit;
    if (!au || !au.engineHandle || !_nativeView) return;
    manifold_auv3_view_sync_state(_nativeView, au.engineHandle);
    [self paintFrameForce:NO];
}

- (void)paintFrameForce:(BOOL)force {
    ManifoldAUAudioUnit *au = _audioUnit;
    if (!au || !au.engineHandle || !_nativeView || _rgba.empty()) return;
    NSTimeInterval now = [NSDate timeIntervalSinceReferenceDate] - _startTime;
    if (manifold_auv3_view_render(_nativeView, now, force ? true : false, _rgba.data(), _rgba.size())) {
        [self setNeedsDisplay:YES];
    }
    ManifoldAuv3GuiGesture gesture{};
    while (manifold_auv3_view_pop_gesture(_nativeView, au.engineHandle, &gesture)) {
        AUParameter *param = [au.parameterTree parameterWithAddress:gesture.address];
        if (!param) continue;
        AUParameterAutomationEventType evType = AUParameterAutomationEventTypeValue;
        if (gesture.kind == 1) evType = AUParameterAutomationEventTypeTouch;
        else if (gesture.kind == 3) evType = AUParameterAutomationEventTypeRelease;
        [param setValue:gesture.value
             originator:nullptr
             atHostTime:0
              eventType:evType];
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
        // View is flipped; flip CGContext vertically so top-left RGBA row 0 draws at top.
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

@implementation ManifoldAUViewController {
    ManifoldAUAudioUnit *_audioUnit;
    ManifoldNativeCanvasView *_canvasView;
}

- (AUAudioUnit *)createAudioUnitWithComponentDescription:(AudioComponentDescription)desc
                                                   error:(NSError **)error {
    _audioUnit = [[ManifoldAUAudioUnit alloc] initWithComponentDescription:desc
                                                                   options:0
                                                                     error:error];
    if (_audioUnit && self.isViewLoaded) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [self attachCanvas];
        });
    }
    return _audioUnit;
}

- (void)loadView {
    NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 560, 380)];
    self.view = root;
    self.preferredContentSize = NSMakeSize(560, 380);
    [self attachCanvas];
}

- (void)attachCanvas {
    if (!_audioUnit || _canvasView) return;
    _canvasView = [[ManifoldNativeCanvasView alloc] initWithAudioUnit:_audioUnit];
    _canvasView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    NSSize pref = _canvasView.frame.size;
    self.preferredContentSize = pref;
    self.view.frame = NSMakeRect(0, 0, pref.width, pref.height);
    _canvasView.frame = self.view.bounds;
    [self.view addSubview:_canvasView];
}

@end
