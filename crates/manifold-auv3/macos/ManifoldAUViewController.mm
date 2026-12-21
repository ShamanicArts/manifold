#import "ManifoldAUViewController.h"
#import "ManifoldAUAudioUnit.h"

#import <AppKit/AppKit.h>

@interface ManifoldAUViewController ()
- (void)handleGuiGesture:(const ManifoldAuv3GuiGesture *)gesture;
@end

static void manifold_auv3_gesture_trampoline(void *ctx, const ManifoldAuv3GuiGesture *gesture) {
    if (!ctx || !gesture) return;
    ManifoldAUViewController *controller = (__bridge ManifoldAUViewController *)ctx;
    [controller handleGuiGesture:gesture];
}

@implementation ManifoldAUViewController {
    ManifoldAUAudioUnit *_audioUnit;
    ManifoldAuv3MacosHost *_macosHost;
}

- (AUAudioUnit *)createAudioUnitWithComponentDescription:(AudioComponentDescription)desc
                                                   error:(NSError **)error {
    _audioUnit = [[ManifoldAUAudioUnit alloc] initWithComponentDescription:desc
                                                                   options:0
                                                                     error:error];
    if (_audioUnit && self.isViewLoaded) {
        dispatch_async(dispatch_get_main_queue(), ^{
            [self attachSharedView];
        });
    }
    return _audioUnit;
}

- (void)loadView {
    NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 560, 380)];
    self.view = root;
    self.preferredContentSize = NSMakeSize(560, 380);
    [self attachSharedView];
}

- (void)attachSharedView {
    if (!_audioUnit || !_audioUnit.engineHandle || !self.view || _macosHost) return;
    uint32_t prefW = 560;
    uint32_t prefH = 380;
    _macosHost = manifold_auv3_macos_view_attach(
        _audioUnit.engineHandle,
        (__bridge void *)self.view,
        &prefW,
        &prefH,
        manifold_auv3_gesture_trampoline,
        (__bridge void *)self);
    if (_macosHost) {
        NSSize pref = NSMakeSize((CGFloat)prefW, (CGFloat)prefH);
        self.preferredContentSize = pref;
        self.view.frame = NSMakeRect(0, 0, pref.width, pref.height);
    }
}

- (void)viewDidLayout {
    [super viewDidLayout];
    if (_macosHost && self.view) {
        NSSize sz = self.view.bounds.size;
        if (sz.width >= 1.0 && sz.height >= 1.0) {
            manifold_auv3_macos_view_resize(_macosHost, (uint32_t)sz.width, (uint32_t)sz.height);
        }
    }
}

- (void)handleGuiGesture:(const ManifoldAuv3GuiGesture *)gesture {
    if (!_audioUnit || !gesture) return;
    AUParameter *param = [_audioUnit.parameterTree parameterWithAddress:gesture->address];
    if (!param) return;
    AUParameterAutomationEventType evType = AUParameterAutomationEventTypeValue;
    if (gesture->kind == 1) evType = AUParameterAutomationEventTypeTouch;
    else if (gesture->kind == 3) evType = AUParameterAutomationEventTypeRelease;
    [param setValue:gesture->value
         originator:nullptr
         atHostTime:0
          eventType:evType];
}

- (void)dealloc {
    if (_macosHost) {
        manifold_auv3_macos_view_detach(_macosHost);
        _macosHost = nullptr;
    }
}

@end
