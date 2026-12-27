// Zero-WebView macOS NSView presenter for Manifold's egui PluginView.
// Embeds directly as a child NSView of a CLAP or VST3 host Cocoa window,
// blits premultiplied RGBA8 pixels via CoreGraphics, forwards keyboard + focus
// events, and bridges NSAccessibility / VoiceOver via `accesskit_macos`.

#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <objc/runtime.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <mutex>
#include <new>
#include <string>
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

// Unique per loaded module image: each plug-in binary gets its own Obj-C class
// names so two Manifold plug-ins in one host process never collide or leave a
// dangling class after unload.
static const char kModuleTag = 0;

struct ManifoldEmbeddedState {
    ManifoldGui *_gui = nullptr;
    MacosA11y *_a11y = nullptr;
    std::vector<uint8_t> _rgba;
    uint32_t _pixelWidth = 0;
    uint32_t _pixelHeight = 0;
    __strong NSTimer *_timer = nil;
    NSTimeInterval _startTime = 0;
    __strong NSTrackingArea *_trackingArea = nil;
    ManifoldTickFn _tickFn = nullptr;
    void *_tickCtx = nullptr;
    __strong NSWindow *_observedWindow = nil;
};

static Class gManifoldViewClass = Nil;
static ptrdiff_t gManifoldStateOffset = -1;
static std::once_flag gManifoldClassOnce;

static Class gManifoldSelftestWindowClass = Nil;
static std::once_flag gManifoldSelftestWindowClassOnce;

static ManifoldEmbeddedState *manifold_view_state(void *self_ptr) {
    if (!self_ptr || gManifoldStateOffset < 0) return nullptr;
    return *reinterpret_cast<ManifoldEmbeddedState **>(
        static_cast<uint8_t *>(self_ptr) + gManifoldStateOffset);
}

static void manifold_view_set_state(void *self_ptr, ManifoldEmbeddedState *state) {
    if (!self_ptr || gManifoldStateOffset < 0) return;
    *reinterpret_cast<ManifoldEmbeddedState **>(
        static_cast<uint8_t *>(self_ptr) + gManifoldStateOffset) = state;
}

template <typename Fn>
static Fn manifold_nsview_super_imp(const char *selector_name) {
    IMP imp = class_getMethodImplementation([NSView class], sel_registerName(selector_name));
    return reinterpret_cast<Fn>(imp);
}

static const char *manifold_type_string(std::initializer_list<const char *> parts) {
    std::string joined;
    for (const char *part : parts) joined += part;
    char *copy = new char[joined.size() + 1];
    std::memcpy(copy, joined.c_str(), joined.size() + 1);
    return copy;
}

static void manifold_register_method(
    Class cls, const char *name, IMP imp, const char *custom_types = nullptr) {
    SEL sel = sel_registerName(name);
    const char *types = custom_types;
    if (!types) {
        Method inherited = class_getInstanceMethod([NSView class], sel);
        types = inherited ? method_getTypeEncoding(inherited) : "v@:";
    }
    class_addMethod(cls, sel, imp, types);
}

static void manifold_detach_accessibility(ManifoldEmbeddedState *st) {
    if (st && st->_a11y) {
        manifold_macos_a11y_detach(st->_a11y);
        st->_a11y = nullptr;
    }
}

static void manifold_unobserve_window(void *self_ptr, ManifoldEmbeddedState *st) {
    if (!st || !st->_observedWindow) return;
    __unsafe_unretained id self = (__bridge id)self_ptr;
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    [center removeObserver:self
                       name:NSWindowDidBecomeKeyNotification
                     object:st->_observedWindow];
    [center removeObserver:self
                       name:NSWindowDidResignKeyNotification
                     object:st->_observedWindow];
    st->_observedWindow = nil;
}

static void manifold_paint_force(id self, ManifoldEmbeddedState *st, BOOL force) {
    if (!st || !st->_gui || st->_rgba.empty()) return;
    NSTimeInterval now = [NSDate timeIntervalSinceReferenceDate] - st->_startTime;
    if (manifold_gui_frame(
            st->_gui, now, force ? true : false, st->_rgba.data(), st->_rgba.size())) {
        if (st->_a11y) {
            manifold_macos_a11y_update(st->_a11y, st->_gui);
        }
        [(NSView *)self setNeedsDisplay:YES];
    }
}

static void manifold_sync_focus_state_with_first_responder(
    id self, ManifoldEmbeddedState *st, BOOL isFirstResponder) {
    if (!st || !st->_gui) return;
    NSWindow *window = [(NSView *)self window];
    BOOL isFocused = (window != nil) && window.isKeyWindow && isFirstResponder;
    manifold_gui_set_focus(st->_gui, isFocused ? true : false);
    manifold_paint_force(self, st, YES);
    if (st->_a11y) {
        manifold_macos_a11y_set_focus(st->_a11y, isFocused ? true : false);
    }
}

static void manifold_sync_focus_state(id self, ManifoldEmbeddedState *st) {
    NSWindow *window = [(NSView *)self window];
    manifold_sync_focus_state_with_first_responder(
        self, st, (window != nil && window.firstResponder == (id)self) ? YES : NO);
}

static void manifold_update_backing_size(id self, ManifoldEmbeddedState *st) {
    if (!st || !st->_gui) return;
    NSView *view = (NSView *)self;
    NSWindow *window = view.window;
    CGFloat scale = window ? window.backingScaleFactor : 1.0;
    if (scale < 1.0) scale = 1.0;
    uint32_t w = (uint32_t)std::max(320.0, std::round(view.bounds.size.width * scale));
    uint32_t h = (uint32_t)std::max(160.0, std::round(view.bounds.size.height * scale));
    if (w != st->_pixelWidth || h != st->_pixelHeight) {
        st->_pixelWidth = w;
        st->_pixelHeight = h;
        st->_rgba.assign((size_t)w * (size_t)h * 4, 0);
    }
    manifold_gui_resize(st->_gui, st->_pixelWidth, st->_pixelHeight, (float)scale);
}

static void manifold_paint_force_impl(void *self_ptr, SEL _cmd, BOOL force);
static void manifold_view_on_timer_imp(void *self_ptr, SEL _cmd);
static void manifold_handle_accessibility_action(void *self_ptr, SEL _cmd);

static void manifold_macos_a11y_action_trampoline(void *ctx) {
    if (!ctx) return;
    id view = (__bridge id)ctx;
    if ([NSThread isMainThread]) {
        manifold_handle_accessibility_action(
            (__bridge void *)view, sel_registerName("handleAccessibilityAction"));
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            manifold_handle_accessibility_action(
                (__bridge void *)view, sel_registerName("handleAccessibilityAction"));
        });
    }
}

static void manifold_view_teardown_impl(void *self_ptr) {
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st) return;
    [st->_timer invalidate];
    st->_timer = nil;
    st->_tickFn = nullptr;
    st->_tickCtx = nullptr;
    manifold_unobserve_window(self_ptr, st);
    // Detach SubclassingAdapter BEFORE removing from superview or freeing _gui.
    manifold_detach_accessibility(st);
    [(NSView *)self removeFromSuperview];
    if (st->_gui) {
        manifold_gui_free(st->_gui);
        st->_gui = nullptr;
    }
}

static void *manifold_view_common_init(
    void *self_ptr, NSRect frame, ManifoldTickFn tickFn, void *tickCtx) {
    auto superInit = manifold_nsview_super_imp<void *(*)(void *, SEL, NSRect)>("initWithFrame:");
    void *result = superInit
        ? superInit(self_ptr, sel_registerName("initWithFrame:"), frame)
        : self_ptr;
    if (!result) return nullptr;

    ManifoldEmbeddedState *st = new (std::nothrow) ManifoldEmbeddedState();
    if (!st) return nullptr;
    st->_tickFn = tickFn;
    st->_tickCtx = tickCtx;
    st->_a11y = nullptr;
    st->_observedWindow = nil;
    st->_startTime = [NSDate timeIntervalSinceReferenceDate];
    st->_pixelWidth = (uint32_t)std::max(320.0, std::round(frame.size.width));
    st->_pixelHeight = (uint32_t)std::max(160.0, std::round(frame.size.height));
    st->_rgba.assign((size_t)st->_pixelWidth * (size_t)st->_pixelHeight * 4, 0);
    st->_gui = manifold_gui_new(st->_pixelWidth, st->_pixelHeight, 1.0f);
    manifold_gui_set_focus(st->_gui, false);
    manifold_view_set_state(result, st);

    NSView *view = (NSView *)(__bridge id)result;
    view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    return result;
}

static void *manifold_view_init_with_frame(
    void *self_ptr, SEL _cmd, NSRect frame, ManifoldTickFn tickFn, void *tickCtx) {
    (void)_cmd;
    return manifold_view_common_init(self_ptr, frame, tickFn, tickCtx);
}

static void manifold_view_detach_accessibility_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    manifold_detach_accessibility(manifold_view_state(self_ptr));
}

static void manifold_view_unobserve_window_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    manifold_unobserve_window(self_ptr, manifold_view_state(self_ptr));
}

static void manifold_view_teardown_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    manifold_view_teardown_impl(self_ptr);
}

static void manifold_view_dealloc_imp(void *self_ptr, SEL _cmd) {
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (st) {
        [st->_timer invalidate];
        st->_timer = nil;
        manifold_unobserve_window(self_ptr, st);
        manifold_detach_accessibility(st);
        if (st->_gui) {
            manifold_gui_free(st->_gui);
            st->_gui = nullptr;
        }
        manifold_view_set_state(self_ptr, nullptr);
        delete st;
    }
    auto superDealloc = manifold_nsview_super_imp<void (*)(void *, SEL)>("dealloc");
    if (superDealloc) superDealloc(self_ptr, _cmd);
}

static BOOL manifold_view_is_flipped_imp(void *self_ptr, SEL _cmd) {
    (void)self_ptr;
    (void)_cmd;
    return YES;
}

static BOOL manifold_view_accepts_first_responder_imp(void *self_ptr, SEL _cmd) {
    (void)self_ptr;
    (void)_cmd;
    return YES;
}

static BOOL manifold_view_can_become_key_view_imp(void *self_ptr, SEL _cmd) {
    (void)self_ptr;
    (void)_cmd;
    return YES;
}

static void manifold_view_sync_focus_with_responder_imp(
    void *self_ptr, SEL _cmd, BOOL isFirstResponder) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    manifold_sync_focus_state_with_first_responder(
        self, manifold_view_state(self_ptr), isFirstResponder);
}

static void manifold_view_sync_focus_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    manifold_sync_focus_state(self, manifold_view_state(self_ptr));
}

static BOOL manifold_view_become_first_responder_imp(void *self_ptr, SEL _cmd) {
    auto superCall = manifold_nsview_super_imp<BOOL (*)(void *, SEL)>("becomeFirstResponder");
    BOOL ok = superCall ? superCall(self_ptr, _cmd) : YES;
    if (ok) {
        // AppKit invokes becomeFirstResponder BEFORE updating window.firstResponder.
        id self = (__bridge id)self_ptr;
        manifold_sync_focus_state_with_first_responder(
            self, manifold_view_state(self_ptr), YES);
    }
    return ok;
}

static BOOL manifold_view_resign_first_responder_imp(void *self_ptr, SEL _cmd) {
    auto superCall = manifold_nsview_super_imp<BOOL (*)(void *, SEL)>("resignFirstResponder");
    BOOL ok = superCall ? superCall(self_ptr, _cmd) : YES;
    if (ok) {
        // AppKit invokes resignFirstResponder BEFORE clearing window.firstResponder.
        id self = (__bridge id)self_ptr;
        manifold_sync_focus_state_with_first_responder(
            self, manifold_view_state(self_ptr), NO);
    }
    return ok;
}

static void manifold_view_on_window_key_changed_imp(void *self_ptr, SEL _cmd, void *note_ptr) {
    (void)_cmd;
    (void)note_ptr;
    id self = (__bridge id)self_ptr;
    manifold_sync_focus_state(self, manifold_view_state(self_ptr));
}

static void manifold_view_did_move_to_window_imp(void *self_ptr, SEL _cmd) {
    auto superCall = manifold_nsview_super_imp<void (*)(void *, SEL)>("viewDidMoveToWindow");
    if (superCall) superCall(self_ptr, _cmd);
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st) return;
    [st->_timer invalidate];
    st->_timer = nil;
    manifold_unobserve_window(self_ptr, st);
    NSWindow *window = [(NSView *)self window];
    if (window) {
        st->_observedWindow = window;
        NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
        [center addObserver:self
                   selector:sel_registerName("onWindowKeyChanged:")
                       name:NSWindowDidBecomeKeyNotification
                     object:st->_observedWindow];
        [center addObserver:self
                   selector:sel_registerName("onWindowKeyChanged:")
                       name:NSWindowDidResignKeyNotification
                     object:st->_observedWindow];
        manifold_update_backing_size(self, st);
        if (!st->_a11y && st->_gui) {
            st->_a11y = manifold_macos_a11y_attach(
                (__bridge void *)self,
                st->_gui,
                manifold_macos_a11y_action_trampoline,
                (__bridge void *)self);
        }
        manifold_paint_force(self, st, YES);
        manifold_sync_focus_state(self, st);
        __weak id weakSelf = self;
        NSTimer *timer = [NSTimer timerWithTimeInterval:(1.0 / 30.0)
                                                repeats:YES
                                                  block:^(NSTimer * _Nonnull timerArg) {
            (void)timerArg;
            id strongSelf = weakSelf;
            if (!strongSelf) return;
            manifold_view_on_timer_imp(
                (__bridge void *)strongSelf, sel_registerName("onTimer"));
        }];
        st->_timer = timer;
        [[NSRunLoop mainRunLoop] addTimer:timer forMode:NSRunLoopCommonModes];
    } else {
        manifold_detach_accessibility(st);
    }
}

static void manifold_view_update_tracking_areas_imp(void *self_ptr, SEL _cmd) {
    auto superCall = manifold_nsview_super_imp<void (*)(void *, SEL)>("updateTrackingAreas");
    if (superCall) superCall(self_ptr, _cmd);
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st) return;
    NSView *view = (NSView *)self;
    if (st->_trackingArea) {
        [view removeTrackingArea:st->_trackingArea];
    }
    NSTrackingAreaOptions opts = NSTrackingMouseMoved | NSTrackingMouseEnteredAndExited |
                                 NSTrackingActiveAlways | NSTrackingInVisibleRect;
    st->_trackingArea = [[NSTrackingArea alloc] initWithRect:view.bounds
                                                     options:opts
                                                       owner:self
                                                    userInfo:nil];
    [view addTrackingArea:st->_trackingArea];
}

static void manifold_view_set_frame_size_imp(void *self_ptr, SEL _cmd, NSSize newSize) {
    auto superCall =
        manifold_nsview_super_imp<void (*)(void *, SEL, NSSize)>("setFrameSize:");
    if (superCall) superCall(self_ptr, _cmd, newSize);
    id self = (__bridge id)self_ptr;
    manifold_update_backing_size(self, manifold_view_state(self_ptr));
}

static void manifold_view_update_backing_size_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    manifold_update_backing_size(self, manifold_view_state(self_ptr));
}

static uint32_t manifold_view_modifiers_from_event_imp(
    void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)self_ptr;
    (void)_cmd;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSEventModifierFlags flags = event.modifierFlags;
    uint32_t bits = 0;
    if (flags & NSEventModifierFlagShift) bits |= 1;
    if (flags & NSEventModifierFlagControl) bits |= 2;
    if (flags & NSEventModifierFlagOption) bits |= 4;
    if (flags & NSEventModifierFlagCommand) bits |= 8;
    return bits;
}

static NSPoint manifold_view_local_point_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    NSView *self = (NSView *)(__bridge id)self_ptr;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    return [self convertPoint:event.locationInWindow fromView:nil];
}

static void manifold_view_mouse_moved_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    manifold_gui_pointer_move(st->_gui, (float)p.x, (float)p.y);
    manifold_paint_force(self, st, NO);
}

static void manifold_view_mouse_exited_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    (void)event_ptr;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    manifold_gui_pointer_gone(st->_gui);
    manifold_paint_force(self, st, NO);
}

static void manifold_view_mouse_down_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSWindow *window = [(NSView *)self window];
    if (window && window.firstResponder != self) {
        [window makeFirstResponder:self];
    }
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    uint32_t modifiers =
        manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    manifold_gui_pointer_button(st->_gui, (float)p.x, (float)p.y, 0, true, modifiers);
    manifold_paint_force(self, st, YES);
    if (st->_tickFn) {
        st->_tickFn(st->_tickCtx);
    }
}

static void manifold_view_mouse_dragged_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    manifold_gui_pointer_move(st->_gui, (float)p.x, (float)p.y);
    manifold_paint_force(self, st, YES);
    if (st->_tickFn) {
        st->_tickFn(st->_tickCtx);
    }
}

static void manifold_view_mouse_up_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    uint32_t modifiers =
        manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    manifold_gui_pointer_button(st->_gui, (float)p.x, (float)p.y, 0, false, modifiers);
    manifold_paint_force(self, st, YES);
    if (st->_tickFn) {
        st->_tickFn(st->_tickCtx);
    }
}

static void manifold_view_right_mouse_down_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSWindow *window = [(NSView *)self window];
    if (window && window.firstResponder != self) {
        [window makeFirstResponder:self];
    }
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    uint32_t modifiers =
        manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    manifold_gui_pointer_button(st->_gui, (float)p.x, (float)p.y, 1, true, modifiers);
    manifold_paint_force(self, st, YES);
}

static void manifold_view_right_mouse_up_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    NSPoint p = [(NSView *)self convertPoint:event.locationInWindow fromView:nil];
    uint32_t modifiers =
        manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    manifold_gui_pointer_button(st->_gui, (float)p.x, (float)p.y, 1, false, modifiers);
    manifold_paint_force(self, st, YES);
}

static void manifold_view_scroll_wheel_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    uint32_t modifiers =
        manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    manifold_gui_scroll(
        st->_gui,
        (float)event.scrollingDeltaX,
        (float)event.scrollingDeltaY,
        modifiers);
    manifold_paint_force(self, st, YES);
}

static void manifold_view_key_down_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    uint32_t mods = manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    uint32_t code =
        manifold_translate_macos_keycode(event.keyCode, event.charactersIgnoringModifiers);
    if (code != 0) {
        manifold_gui_key(st->_gui, code, true, event.isARepeat ? true : false, mods);
    }
    NSString *chars = event.characters;
    if (chars && chars.length > 0 && !(mods & (2 | 8))) {
        unichar ch = [chars characterAtIndex:0];
        if (ch >= 0x20 && ch < 0x7F) {
            const char *utf8 = chars.UTF8String;
            if (utf8) {
                manifold_gui_text(st->_gui, utf8);
            }
        }
    }
    manifold_paint_force(self, st, YES);
    if (st->_tickFn) {
        st->_tickFn(st->_tickCtx);
    }
}

static void manifold_view_key_up_imp(void *self_ptr, SEL _cmd, void *event_ptr) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSEvent *event = (__bridge NSEvent *)event_ptr;
    uint32_t mods = manifold_view_modifiers_from_event_imp(self_ptr, _cmd, event_ptr);
    uint32_t code =
        manifold_translate_macos_keycode(event.keyCode, event.charactersIgnoringModifiers);
    if (code != 0) {
        manifold_gui_key(st->_gui, code, false, false, mods);
        manifold_paint_force(self, st, YES);
        if (st->_tickFn) {
            st->_tickFn(st->_tickCtx);
        }
    }
}

static void manifold_handle_accessibility_action(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    // Defer paint + AccessKit tree update to the next main-queue turn so
    // `accesskit_macos::Context::do_action` finishes and releases its internal
    // RefCell borrow before `manifold_macos_a11y_update` runs.
    __weak id weakSelf = (__bridge id)self_ptr;
    dispatch_async(dispatch_get_main_queue(), ^{
        id strongSelf = weakSelf;
        if (!strongSelf) return;
        void *strongPtr = (__bridge void *)strongSelf;
        ManifoldEmbeddedState *state = manifold_view_state(strongPtr);
        if (!state || !state->_gui) return;
        manifold_paint_force(strongSelf, state, YES);
        if (state->_tickFn) {
            state->_tickFn(state->_tickCtx);
        }
    });
}

static void manifold_view_handle_accessibility_action_imp(void *self_ptr, SEL _cmd) {
    manifold_handle_accessibility_action(self_ptr, _cmd);
}

static void manifold_view_set_host_focus_imp(void *self_ptr, SEL _cmd, BOOL focused) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return;
    NSWindow *window = [(NSView *)self window];
    if (focused && window && window.firstResponder != self) {
        [window makeFirstResponder:self];
    } else if (!focused) {
        manifold_sync_focus_state_with_first_responder(self, st, NO);
    }
}

static BOOL manifold_view_handle_host_key_imp(
    void *self_ptr,
    SEL _cmd,
    uint32_t keyCode,
    uint32_t unicodeCh,
    BOOL pressed,
    uint32_t mods) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return NO;
    NSEventModifierFlags liveFlags = [NSEvent modifierFlags];
    if (liveFlags & NSEventModifierFlagShift) mods |= 1;
    if (liveFlags & NSEventModifierFlagControl) mods |= 2;
    if (liveFlags & NSEventModifierFlagOption) mods |= 4;
    if (liveFlags & NSEventModifierFlagCommand) mods |= 8;
    // Leave Option/Alt chords to macOS / the DAW.
    if (mods & 4) return NO;
    bool hasCmd = (mods & (2 | 8)) != 0;
    bool isNavKey = (keyCode >= 1 && keyCode <= 14) && !hasCmd;
    bool wantsText = manifold_gui_wants_keyboard_input(st->_gui);
    if (!isNavKey && !wantsText) return NO;
    NSWindow *window = [(NSView *)self window];
    if (pressed && window && window.firstResponder != self) {
        [window makeFirstResponder:self];
    }
    bool delivered = false;
    if (keyCode != 0) {
        manifold_gui_key(st->_gui, keyCode, pressed ? true : false, false, mods);
        delivered = true;
    }
    if (pressed && wantsText && !hasCmd && unicodeCh >= 0x20 && unicodeCh < 0x7F) {
        char utf8[2] = {(char)unicodeCh, 0};
        manifold_gui_text(st->_gui, utf8);
        delivered = true;
    }
    if (delivered) {
        manifold_paint_force(self, st, YES);
    }
    return delivered ? YES : NO;
}

static BOOL manifold_view_receive_line_imp(
    void *self_ptr, SEL _cmd, const char *line) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui || !line) return NO;
    int32_t res = manifold_gui_receive_line(st->_gui, line);
    if (res > 0) {
        manifold_paint_force(self, st, NO);
    }
    return res >= 0 ? YES : NO;
}

static size_t manifold_view_pop_outbound_imp(
    void *self_ptr, SEL _cmd, char *buf, size_t cap) {
    (void)_cmd;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || !st->_gui) return 0;
    return manifold_gui_take_outbound(st->_gui, buf, cap);
}

static void manifold_view_on_timer_imp(void *self_ptr, SEL _cmd) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st) return;
    manifold_paint_force(self, st, NO);
    if (st->_tickFn) {
        st->_tickFn(st->_tickCtx);
    }
}

static void manifold_paint_force_impl(void *self_ptr, SEL _cmd, BOOL force) {
    (void)_cmd;
    id self = (__bridge id)self_ptr;
    manifold_paint_force(self, manifold_view_state(self_ptr), force);
}

static void manifold_view_draw_rect_imp(void *self_ptr, SEL _cmd, NSRect dirtyRect) {
    (void)_cmd;
    (void)dirtyRect;
    ManifoldEmbeddedState *st = manifold_view_state(self_ptr);
    if (!st || st->_rgba.empty() || st->_pixelWidth == 0 || st->_pixelHeight == 0) return;

    CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
    if (!ctx) return;

    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGDataProviderRef provider = CGDataProviderCreateWithData(
        nullptr, st->_rgba.data(), st->_rgba.size(), nullptr);
    CGImageRef img = CGImageCreate(
        st->_pixelWidth,
        st->_pixelHeight,
        8,
        32,
        (size_t)st->_pixelWidth * 4,
        cs,
        (CGBitmapInfo)(kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast),
        provider,
        nullptr,
        false,
        kCGRenderingIntentDefault);

    if (img) {
        NSView *self = (NSView *)(__bridge id)self_ptr;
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

static Class manifold_embedded_view_class(void) {
    std::call_once(gManifoldClassOnce, []() {
        char name[160];
        std::snprintf(
            name,
            sizeof(name),
            "ManifoldEmbeddedNSView_%016lx",
            (unsigned long)(uintptr_t)&kModuleTag);
        Class cls = objc_allocateClassPair([NSView class], name, 0);
        if (!cls) return;
        if (!class_addIvar(
                cls,
                "manifoldState",
                sizeof(ManifoldEmbeddedState *),
                (uint8_t)__builtin_ctz((unsigned)sizeof(ManifoldEmbeddedState *)),
                @encode(void *))) {
            objc_disposeClassPair(cls);
            return;
        }

        // NSView / NSResponder / NSObject overrides inherit exact type encodings.
        manifold_register_method(cls, "dealloc", (IMP)manifold_view_dealloc_imp);
        manifold_register_method(cls, "isFlipped", (IMP)manifold_view_is_flipped_imp);
        manifold_register_method(
            cls, "acceptsFirstResponder", (IMP)manifold_view_accepts_first_responder_imp);
        manifold_register_method(
            cls, "canBecomeKeyView", (IMP)manifold_view_can_become_key_view_imp);
        manifold_register_method(
            cls,
            "becomeFirstResponder",
            (IMP)manifold_view_become_first_responder_imp);
        manifold_register_method(
            cls,
            "resignFirstResponder",
            (IMP)manifold_view_resign_first_responder_imp);
        manifold_register_method(
            cls,
            "viewDidMoveToWindow",
            (IMP)manifold_view_did_move_to_window_imp);
        manifold_register_method(
            cls,
            "updateTrackingAreas",
            (IMP)manifold_view_update_tracking_areas_imp);
        manifold_register_method(
            cls, "setFrameSize:", (IMP)manifold_view_set_frame_size_imp);
        manifold_register_method(cls, "mouseMoved:", (IMP)manifold_view_mouse_moved_imp);
        manifold_register_method(cls, "mouseExited:", (IMP)manifold_view_mouse_exited_imp);
        manifold_register_method(cls, "mouseDown:", (IMP)manifold_view_mouse_down_imp);
        manifold_register_method(cls, "mouseDragged:", (IMP)manifold_view_mouse_dragged_imp);
        manifold_register_method(cls, "mouseUp:", (IMP)manifold_view_mouse_up_imp);
        manifold_register_method(
            cls, "rightMouseDown:", (IMP)manifold_view_right_mouse_down_imp);
        manifold_register_method(cls, "rightMouseUp:", (IMP)manifold_view_right_mouse_up_imp);
        manifold_register_method(cls, "scrollWheel:", (IMP)manifold_view_scroll_wheel_imp);
        manifold_register_method(cls, "keyDown:", (IMP)manifold_view_key_down_imp);
        manifold_register_method(cls, "keyUp:", (IMP)manifold_view_key_up_imp);
        manifold_register_method(cls, "drawRect:", (IMP)manifold_view_draw_rect_imp);

        // Custom presenter selectors.
        manifold_register_method(
            cls,
            "initWithFrame:tickFn:tickCtx:",
            (IMP)manifold_view_init_with_frame,
            manifold_type_string({"@", "@", ":", @encode(NSRect), "^?", "^v"}));
        manifold_register_method(
            cls,
            "detachAccessibility",
            (IMP)manifold_view_detach_accessibility_imp,
            "v@:");
        manifold_register_method(
            cls, "unobserveWindow", (IMP)manifold_view_unobserve_window_imp, "v@:");
        manifold_register_method(cls, "teardown", (IMP)manifold_view_teardown_imp, "v@:");
        manifold_register_method(
            cls,
            "syncFocusStateWithFirstResponder:",
            (IMP)manifold_view_sync_focus_with_responder_imp,
            manifold_type_string({"v", "@", ":", @encode(BOOL)}));
        manifold_register_method(
            cls, "syncFocusState", (IMP)manifold_view_sync_focus_imp, "v@:");
        manifold_register_method(
            cls,
            "onWindowKeyChanged:",
            (IMP)manifold_view_on_window_key_changed_imp,
            manifold_type_string({"v", "@", ":", "@"}));
        manifold_register_method(
            cls,
            "updateBackingSize",
            (IMP)manifold_view_update_backing_size_imp,
            "v@:");
        manifold_register_method(
            cls,
            "modifiersFromEvent:",
            (IMP)manifold_view_modifiers_from_event_imp,
            manifold_type_string({@encode(uint32_t), "@", ":", "@"}));
        manifold_register_method(
            cls,
            "localPoint:",
            (IMP)manifold_view_local_point_imp,
            manifold_type_string({@encode(NSPoint), "@", ":", "@"}));
        manifold_register_method(
            cls,
            "handleAccessibilityAction",
            (IMP)manifold_view_handle_accessibility_action_imp,
            "v@:");
        manifold_register_method(
            cls,
            "setHostFocus:",
            (IMP)manifold_view_set_host_focus_imp,
            manifold_type_string({"v", "@", ":", @encode(BOOL)}));
        manifold_register_method(
            cls,
            "handleHostKeyCode:unicodeChar:pressed:modifiers:",
            (IMP)manifold_view_handle_host_key_imp,
            manifold_type_string({
                @encode(BOOL),
                "@",
                ":",
                @encode(uint32_t),
                @encode(uint32_t),
                @encode(BOOL),
                @encode(uint32_t),
            }));
        manifold_register_method(
            cls,
            "receiveLine:",
            (IMP)manifold_view_receive_line_imp,
            manifold_type_string({@encode(BOOL), "@", ":", "*"}));
        manifold_register_method(
            cls,
            "popOutboundInto:cap:",
            (IMP)manifold_view_pop_outbound_imp,
            manifold_type_string({@encode(size_t), "@", ":", "*", @encode(size_t)}));
        manifold_register_method(cls, "onTimer", (IMP)manifold_view_on_timer_imp, "v@:");
        manifold_register_method(
            cls,
            "paintForce:",
            (IMP)manifold_paint_force_impl,
            manifold_type_string({"v", "@", ":", @encode(BOOL)}));

        objc_registerClassPair(cls);
        Ivar ivar = class_getInstanceVariable(cls, "manifoldState");
        if (!ivar) return;
        gManifoldStateOffset = ivar_getOffset(ivar);
        gManifoldViewClass = cls;
    });
    return gManifoldViewClass;
}

static BOOL manifold_selftest_can_become_key_imp(void *self_ptr, SEL _cmd) {
    (void)self_ptr;
    (void)_cmd;
    return YES;
}

static BOOL manifold_selftest_is_key_imp(void *self_ptr, SEL _cmd) {
    (void)self_ptr;
    (void)_cmd;
    return YES;
}

static Class manifold_selftest_window_class(void) {
    std::call_once(gManifoldSelftestWindowClassOnce, []() {
        char name[160];
        std::snprintf(
            name,
            sizeof(name),
            "ManifoldSelftestWindow_%016lx",
            (unsigned long)(uintptr_t)&kModuleTag);
        Class cls = objc_allocateClassPair([NSWindow class], name, 0);
        if (!cls) return;
        SEL canBecomeKeySel = sel_registerName("canBecomeKeyWindow");
        Method canBecomeKeyMethod = class_getInstanceMethod([NSWindow class], canBecomeKeySel);
        class_addMethod(
            cls,
            canBecomeKeySel,
            (IMP)manifold_selftest_can_become_key_imp,
            canBecomeKeyMethod ? method_getTypeEncoding(canBecomeKeyMethod) : "c@:");
        SEL isKeySel = sel_registerName("isKeyWindow");
        Method isKeyMethod = class_getInstanceMethod([NSWindow class], isKeySel);
        class_addMethod(
            cls,
            isKeySel,
            (IMP)manifold_selftest_is_key_imp,
            isKeyMethod ? method_getTypeEncoding(isKeyMethod) : "c@:");
        objc_registerClassPair(cls);
        gManifoldSelftestWindowClass = cls;
    });
    return gManifoldSelftestWindowClass;
}

extern "C" {

void *manifold_macos_view_open(
    void *parent_nsview,
    uint32_t width,
    uint32_t height,
    ManifoldTickFn tick_fn,
    void *tick_ctx) {
    if (!parent_nsview) return nullptr;
    Class cls = manifold_embedded_view_class();
    if (!cls) return nullptr;
    NSView *parent = (__bridge NSView *)parent_nsview;
    NSRect frame = parent.bounds;
    if (frame.size.width < 1.0 || frame.size.height < 1.0) {
        frame = NSMakeRect(0, 0, width > 0 ? width : 560, height > 0 ? height : 380);
    }
    id view = [(id)cls alloc];
    if (!view) return nullptr;
    void *initialized = manifold_view_common_init(
        (__bridge void *)view, frame, tick_fn, tick_ctx);
    if (!initialized) return nullptr;
    [parent addSubview:(NSView *)view];
    return (__bridge_retained void *)view;
}

bool manifold_macos_view_send(void *handle, const char *line) {
    if (!handle || !line) return false;
    return manifold_view_receive_line_imp(
               handle, sel_registerName("receiveLine:"), line)
        ? true
        : false;
}

size_t manifold_macos_view_poll_one(void *handle, char *out_buf, size_t out_cap) {
    if (!handle || !out_buf || out_cap < 2) return 0;
    return manifold_view_pop_outbound_imp(
        handle, sel_registerName("popOutboundInto:cap:"), out_buf, out_cap);
}

void manifold_macos_view_set_focus(void *handle, bool focused) {
    if (!handle) return;
    manifold_view_set_host_focus_imp(
        handle, sel_registerName("setHostFocus:"), focused ? YES : NO);
}

bool manifold_macos_view_handle_host_key(
    void *handle,
    uint32_t key_code,
    uint32_t unicode_ch,
    bool pressed,
    uint32_t modifiers) {
    if (!handle) return false;
    return manifold_view_handle_host_key_imp(
               handle,
               sel_registerName("handleHostKeyCode:unicodeChar:pressed:modifiers:"),
               key_code,
               unicode_ch,
               pressed ? YES : NO,
               modifiers)
        ? true
        : false;
}

void manifold_macos_view_close(void *handle) {
    if (!handle) return;
    id view = (__bridge_transfer id)handle;
    manifold_view_teardown_impl((__bridge void *)view);
    (void)view;
}

// Live macOS Cocoa + NSAccessibility self-verification harness called by
// `examples/a11y_host.rs` on macOS. Creates a real NSWindow + embedded
// per-module view, walks live NSAccessibility children/roles/values/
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

int manifold_macos_run_a11y_selftest(const char *state_json) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];

        Class winCls = manifold_selftest_window_class();
        if (!winCls) return 1;
        NSRect winRect = NSMakeRect(120, 90, 760, 520);
        NSWindow *win = [(NSWindow *)[(id)winCls alloc]
            initWithContentRect:winRect
                      styleMask:(NSWindowStyleMaskTitled | NSWindowStyleMaskClosable)
                        backing:NSBackingStoreBuffered
                          defer:NO];
        [win setTitle:@"Manifold A11y Host Parent"];
        [win orderFrontRegardless];

        Class viewCls = manifold_embedded_view_class();
        if (!viewCls) return 1;
        NSView *parent = win.contentView;
        id view = [(id)viewCls alloc];
        if (!view) return 1;
        if (!manifold_view_common_init(
                (__bridge void *)view, parent.bounds, nullptr, nullptr)) {
            return 1;
        }
        [parent addSubview:(NSView *)view];
        manifold_view_receive_line_imp(
            (__bridge void *)view, sel_registerName("receiveLine:"), state_json);
        manifold_view_receive_line_imp(
            (__bridge void *)view, sel_registerName("receiveLine:"), "{\"kind\":\"show\"}");
        [win makeFirstResponder:view];
        manifold_paint_force_impl(
            (__bridge void *)view, sel_registerName("paintForce:"), YES);

        // Drain initial editor-ready
        char buf[4096];
        while (manifold_view_pop_outbound_imp(
                   (__bridge void *)view,
                   sel_registerName("popOutboundInto:cap:"),
                   buf,
                   sizeof(buf))
            > 0) {}

        AxWalkState st;
        NSArray *topChildren = [(NSView *)view accessibilityChildren];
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
            manifold_paint_force_impl(
                (__bridge void *)view, sel_registerName("paintForce:"), YES);
            while (manifold_view_pop_outbound_imp(
                       (__bridge void *)view,
                       sel_registerName("popOutboundInto:cap:"),
                       buf,
                       sizeof(buf))
                > 0) {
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
            manifold_paint_force_impl(
                (__bridge void *)view, sel_registerName("paintForce:"), YES);
            while (manifold_view_pop_outbound_imp(
                       (__bridge void *)view,
                       sel_registerName("popOutboundInto:cap:"),
                       buf,
                       sizeof(buf))
                > 0) {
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
            manifold_paint_force_impl(
                (__bridge void *)view, sel_registerName("paintForce:"), YES);
            if ([driveSlider respondsToSelector:@selector(isAccessibilityFocused)]) {
                axFocusedAfterBecome = [driveSlider isAccessibilityFocused] ? true : false;
            }
            while (manifold_view_pop_outbound_imp(
                       (__bridge void *)view,
                       sel_registerName("popOutboundInto:cap:"),
                       buf,
                       sizeof(buf))
                > 0) {}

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
            manifold_view_key_down_imp(
                (__bridge void *)view,
                sel_registerName("keyDown:"),
                (__bridge void *)rightEv);
            manifold_paint_force_impl(
                (__bridge void *)view, sel_registerName("paintForce:"), YES);
            while (manifold_view_pop_outbound_imp(
                       (__bridge void *)view,
                       sel_registerName("popOutboundInto:cap:"),
                       buf,
                       sizeof(buf))
                > 0) {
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

        manifold_view_teardown_impl((__bridge void *)view);
        [win close];

        return (driveSlider != nil && syncCheckbox != nil && foundGroup && foundCombo
                && foundTab && driveRectOk && sawDriveGesture && sawSyncGesture
                && focusTransitionsOk && sawKeyDownGesture) ? 0 : 1;
    }
}

} // extern "C"
