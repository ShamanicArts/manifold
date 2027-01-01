#import <Cocoa/Cocoa.h>
#import <CoreGraphics/CoreGraphics.h>

typedef void (*RenderCallback)(void *, uint8_t *, size_t);
typedef void (*MouseCallback)(void *, float, float, int, int);
typedef void (*ScrollCallback)(void *, float);
typedef void (*KeyCallback)(void *, uint16_t, uint32_t, bool);

@interface ManifoldInstallerHostView : NSView
@property (nonatomic, assign) void *rustCtx;
@property (nonatomic, assign) RenderCallback onRender;
@property (nonatomic, assign) MouseCallback onMouse;
@property (nonatomic, assign) ScrollCallback onScroll;
@property (nonatomic, assign) KeyCallback onKey;
@property (nonatomic, assign) uint32_t fbW;
@property (nonatomic, assign) uint32_t fbH;
@property (nonatomic, strong) NSMutableData *rgbaBuf;
@end

@implementation ManifoldInstallerHostView
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }

- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    size_t len = (size_t)self.fbW * (size_t)self.fbH * 4;
    if (self.rgbaBuf.length < len) {
        self.rgbaBuf = [NSMutableData dataWithLength:len];
    }
    uint8_t *bytes = (uint8_t *)self.rgbaBuf.mutableBytes;
    if (self.onRender) {
        self.onRender(self.rustCtx, bytes, len);
    }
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
    CGContextDrawImage(ctx, CGRectMake(0, 0, self.fbW, self.fbH), img);
    CGContextRestoreGState(ctx);
    CGImageRelease(img);
    CGContextRelease(bmp);
    CGColorSpaceRelease(cs);
}

- (void)mouseMoved:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse) self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 0, 0);
}
- (void)mouseDragged:(NSEvent *)e { [self mouseMoved:e]; }
- (void)mouseDown:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse) self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 1, 0);
}
- (void)mouseUp:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse) self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 2, 0);
}
- (void)rightMouseDown:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse) self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 1, 1);
}
- (void)rightMouseUp:(NSEvent *)e {
    NSPoint p = [self convertPoint:e.locationInWindow fromView:nil];
    if (self.onMouse) self.onMouse(self.rustCtx, (float)p.x, (float)p.y, 2, 1);
}
- (void)scrollWheel:(NSEvent *)e {
    if (self.onScroll) self.onScroll(self.rustCtx, (float)e.scrollingDeltaY * 0.25f);
}
- (void)keyDown:(NSEvent *)e {
    uint32_t ch = 0;
    if (e.characters.length > 0) ch = (uint32_t)[e.characters characterAtIndex:0];
    if (self.onKey) self.onKey(self.rustCtx, e.keyCode, ch, true);
}
- (void)keyUp:(NSEvent *)e {
    if (self.onKey) self.onKey(self.rustCtx, e.keyCode, 0, false);
}
@end

int manifold_installer_host_macos_run(
    const char *title,
    uint32_t width,
    uint32_t height,
    bool resizable,
    void *ctx,
    RenderCallback on_render,
    MouseCallback on_mouse,
    ScrollCallback on_scroll,
    KeyCallback on_key
) {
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
        [win setTitle:[NSString stringWithUTF8String:title]];
        [win center];

        ManifoldInstallerHostView *view = [[ManifoldInstallerHostView alloc] initWithFrame:frame];
        view.rustCtx = ctx;
        view.onRender = on_render;
        view.onMouse = on_mouse;
        view.onScroll = on_scroll;
        view.onKey = on_key;
        view.fbW = width;
        view.fbH = height;
        [win setContentView:view];
        [win setAcceptsMouseMovedEvents:YES];
        [win makeFirstResponder:view];
        [win makeKeyAndOrderFront:nil];
        [NSApp activateIgnoringOtherApps:YES];

        NSTimer *timer = [NSTimer scheduledTimerWithTimeInterval:0.025
                                                         repeats:YES
                                                           block:^(NSTimer *t) {
            (void)t;
            if (!win.isVisible) {
                [NSApp stop:nil];
            } else {
                [view setNeedsDisplay:YES];
            }
        }];
        [NSApp run];
        [timer invalidate];
    }
    return 0;
}
