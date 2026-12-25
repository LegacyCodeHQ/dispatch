#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

// The native event loop drains the main queue. Metadata commands exit before it runs.
__attribute__((constructor)) static void installUpdater(void) {
    // Exercise the packaged framework and Info.plist without starting repository sync.
    @autoreleasepool {
        NSArray *args = NSProcessInfo.processInfo.arguments;
        if (args.count == 2 && [args[1] isEqualToString:@"--verify-updater-startup"]) {
            [NSApplication sharedApplication];
            SPUStandardUpdaterController *probe = [[SPUStandardUpdaterController alloc]
                initWithStartingUpdater:NO updaterDelegate:nil userDriverDelegate:nil];
            NSError *error = nil;
            if (![probe.updater startUpdater:&error]) {
                NSLog(@"Sparkle startup failed: %@", error);
                exit(EXIT_FAILURE);
            }
            puts("Sparkle startup verified");
            exit(EXIT_SUCCESS);
        }
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        static SPUStandardUpdaterController *controller;
        controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES
            updaterDelegate:nil userDriverDelegate:nil];
    });
}
