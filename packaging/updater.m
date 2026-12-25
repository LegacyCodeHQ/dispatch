#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

// The native event loop drains the main queue. Metadata commands exit before it runs.
__attribute__((constructor)) static void installUpdater(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        static SPUStandardUpdaterController *controller;
        controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES
            updaterDelegate:nil userDriverDelegate:nil];
    });
}
