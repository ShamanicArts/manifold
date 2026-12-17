#import <AppKit/AppKit.h>

@interface ManifoldHostAppDelegate : NSObject <NSApplicationDelegate>
@end

@implementation ManifoldHostAppDelegate
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    (void)notification;
}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        ManifoldHostAppDelegate *delegate = [[ManifoldHostAppDelegate alloc] init];
        app.delegate = delegate;
        [app run];
    }
    return 0;
}
