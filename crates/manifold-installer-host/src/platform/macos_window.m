#import <Cocoa/Cocoa.h>
#import <CoreGraphics/CoreGraphics.h>
#include <math.h>

typedef void (*RenderCallback)(void *, uint8_t *, size_t);
typedef void (*ResizeCallback)(void *, uint32_t, uint32_t, float);
typedef void (*MouseCallback)(void *, float, float, int, int, uint32_t);
typedef void (*ScrollCallback)(void *, float, uint32_t);
typedef void (*KeyCallback)(void *, uint16_t, uint32_t, uint32_t, bool);
typedef void (*PasteCallback)(void *, const char *);

static uint32_t pack_mac_mods(NSEventModifierFlags flags) {
    uint32_t m = 0;
    if (flags & NSEventModifierFlagShift) m |= 1u;
    if (flags & NSEventModifierFlagControl) m |= 2u;
    if (flags & NSEventModifierFlagOption) m |= 4u;
    if (flags & NSEventModifierFlagCommand) m |= 8u;
    return m;
}

@interface ManifoldInstallerWindowDelegate : NSObject <NSWindowDelegate>
@property (nonatomic, assign) BOOL closed;
@end

@implementation ManifoldInstallerWindowDelegate
- (void)windowWillClose:(NSNotification *)notification {
    (void)notification;
    self.closed = YES;
    [NSApp stop:nil];
    NSEvent *wake = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                       location:NSZeroPoint
                                  modifierFlags:0
                                      timestamp:0
                                   windowNumber:0
                                        context:nil
                                        subtype:0
                                          data1:0
                                          data2:0];
    [NSApp postEvent:wake atStart:YES];
}
@end

@interface ManifoldInstallerHostView : NSView
@property (nonatomic, assign) void *rustCtx;
@property (nonatomic, assign) RenderCallback onRender;
@property (nonatomic, assign) ResizeCallback onResize;
@property (nonatomic, assign) MouseCallback onMouse;
@property (nonatomic, assign) ScrollCallback onScroll;
@property (nonatomic, assign) KeyCallback onKey;
@property (nonatomic, assign) PasteCallback onPaste;
@property (nonatomic, assign) uint32_t fbW;
@property (nonatomic, assign) uint32_t fbH;
@property (nonatomic, assign) BOOL allowResize;
@property (nonatomic, strong) NSMutableData *rgbaBuf;
- (void)syncBackingMetrics;
@end

@implementation ManifoldInstallerHostView
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }

- (void)syncBackingMetrics {
    CGFloat scale = self.window ? self.window.backingScaleFactor : 1.0;
    if (scale < 1.0) scale = 1.0;
    if (scale > 4.0) scale = 4.0;
    uint32_t logicalW = (uint32_t)fmax(160.0, round(self.bounds.size.width));
    uint32_t logicalH = (uint32_t)fmax(120.0, round(self.bounds.size.height));
    uint32_t physW = (uint32_t)fmax(160.0, round((double)logicalW * (double)scale));
    uint32_t physH = (uint32_t)fmax(120.0, round((double)logicalH * (double)scale));
    if (physW != self.fbW || physH != self.fbH) {
        self.fbW = physW;
        self.fbH = physH;
        if (self.onResize && self.rustCtx) {
            self.onResize(self.rustCtx, logicalW, logicalH, (float)scale);
        }
    }
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    if (self.allowResize) {
        [self syncBackingMetrics];
    }
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self syncBackingMetrics];
}

- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    if (!self.rustCtx || !self.onRender) return;
    [self syncBackingMetrics];
    size_t len = (size_t)self.fbW * (size_t)self.fbH * 4;
    if (len == 0) return;
    if (self.rgbaBuf.length < len) {
        self.rgbaBuf = [NSMutableData dataWithLength:len];
    }
    uint8_t *bytes = (uint8_t *)self.rgbaBuf.mutableBytes;
    self.onRender(self.rustCtx, bytes, len);

    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGContextRef bmp = CGBitmapContextCreate(
        bytes, self.fbW, self.fbH, 8, self.fbW * 4, cs,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big
    );
    CGImageRef img = CGBitmapContextCreateImage(bmp);
    CGContextRef ctx = [[NSGraphicsContext currentContext] CGContext];
    CGContextSaveGState(ctx);
    CGContextTranslateCTM(ctx, 0, self.bounds.size.height);
    CGContextScaleCTM(ctx, 1.0, -1.0);
    CGContextDrawImage(ctx, self.bounds, img);
    CGContextRestoreGState(ctx);
    CGImageRelease(img);
    CGContextRelease(bmp);
    CGColorSpaceRelease(cs);
}

- (void)mouseMoved:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse && self.rustCtx) {
        self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 0, 0, pack_mac_mods(e.modifierFlags));
    }
}
- (void)mouseDragged:(NSEvent *)e { [self mouseMoved:e]; }
- (void)mouseDown:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse && self.rustCtx) {
        self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 1, 0, pack_mac_mods(e.modifierFlags));
    }
}
- (void)mouseUp:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse && self.rustCtx) {
        self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 2, 0, pack_mac_mods(e.modifierFlags));
    }
}
- (void)rightMouseDown:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse && self.rustCtx) {
        self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 1, 1, pack_mac_mods(e.modifierFlags));
    }
}
- (void)rightMouseUp:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse && self.rustCtx) {
        self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 2, 1, pack_mac_mods(e.modifierFlags));
    }
}
- (void)scrollWheel:(NSEvent *)e {
    if (self.onScroll && self.rustCtx) {
        self.onScroll(self.rustCtx, (float)e.scrollingDeltaY * 0.25f, pack_mac_mods(e.modifierFlags));
    }
}
- (void)keyDown:(NSEvent *)e {
    uint32_t mods = pack_mac_mods(e.modifierFlags);
    // Handle Cmd+V clipboard paste natively via NSPasteboard.
    if ((mods & 8u) != 0 && e.keyCode == 9) {
        NSString *clip = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        if (clip.length > 0 && self.onPaste && self.rustCtx) {
            self.onPaste(self.rustCtx, [clip UTF8String]);
        }
        return;
    }
    uint32_t ch = 0;
    if (e.characters.length > 0) ch = (uint32_t)[e.characters characterAtIndex:0];
    if (self.onKey && self.rustCtx) {
        self.onKey(self.rustCtx, e.keyCode, ch, mods, true);
    }
}
- (void)keyUp:(NSEvent *)e {
    if (self.onKey && self.rustCtx) {
        self.onKey(self.rustCtx, e.keyCode, 0, pack_mac_mods(e.modifierFlags), false);
    }
}
@end

int manifold_installer_host_macos_run(
    const char *title,
    uint32_t width,
    uint32_t height,
    bool resizable,
    void *ctx,
    RenderCallback on_render,
    ResizeCallback on_resize,
    MouseCallback on_mouse,
    ScrollCallback on_scroll,
    KeyCallback on_key,
    PasteCallback on_paste
) {
    if (![NSThread isMainThread]) {
        return 2;
    }
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];

        NSRect frame = NSMakeRect(0, 0, width, height);
        NSWindowStyleMask style = NSWindowStyleMaskTitled
            | NSWindowStyleMaskClosable
            | NSWindowStyleMaskMiniaturizable;
        if (resizable) {
            style |= NSWindowStyleMaskResizable;
        }
        NSWindow *win = [[NSWindow alloc] initWithContentRect:frame
                                                    styleMask:style
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        [win setReleasedWhenClosed:NO];
        [win setTitle:[NSString stringWithUTF8String:title]];
        [win center];

        ManifoldInstallerWindowDelegate *delegate = [[ManifoldInstallerWindowDelegate alloc] init];
        [win setDelegate:delegate];

        ManifoldInstallerHostView *view = [[ManifoldInstallerHostView alloc] initWithFrame:frame];
        view.rustCtx = ctx;
        view.onRender = on_render;
        view.onResize = on_resize;
        view.onMouse = on_mouse;
        view.onScroll = on_scroll;
        view.onKey = on_key;
        view.onPaste = on_paste;
        view.allowResize = resizable ? YES : NO;
        view.fbW = 0;
        view.fbH = 0;
        [win setContentView:view];
        [win setAcceptsMouseMovedEvents:YES];
        [win makeFirstResponder:view];
        [view syncBackingMetrics];
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];

        NSTimer *timer = [NSTimer scheduledTimerWithTimeInterval:0.025
                                                         repeats:YES
                                                           block:^(NSTimer *t) {
            (void)t;
            if (delegate.closed) {
                [NSApp stop:nil];
            } else if (![win isMiniaturized]) {
                [view setNeedsDisplay:YES];
            }
        }];
        [NSApp run];
        [timer invalidate];

        // Detach callbacks cleanly before Rust state drops.
        view.rustCtx = NULL;
        view.onRender = NULL;
        view.onResize = NULL;
        view.onMouse = NULL;
        view.onScroll = NULL;
        view.onKey = NULL;
        view.onPaste = NULL;
        [win setDelegate:nil];
        [win close];
    }
    return 0;
}
