#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>
#include <stdbool.h>

typedef void (*Prepared)(const char *);
typedef void (*Aborted)(bool);

// Sparkle owns the signed download and installer. Only the app decides
// when the last operation has drained and an immediate quit is safe.
@interface DispatchDriver : NSObject <SPUUpdaterDelegate, SPUUserDriver>
@property(nonatomic) Prepared ready;
@property(nonatomic) Prepared downloading;
@property(nonatomic) void (*finished)(bool current);
@property(nonatomic) BOOL manual;
@property(nonatomic,strong) SUAppcastItem *pending;
@property(nonatomic) Aborted ended;
@property(nonatomic,copy) void (^resume)(void);
@property(nonatomic,copy) NSString *build;
@property(nonatomic) BOOL installing;
@property(nonatomic,strong) SPUUpdater *updater;
- (void)install;
@end

@implementation DispatchDriver
- (void)offer:(SUAppcastItem *)item resume:(void (^)(void))resume {
    self.manual = NO;
    self.pending = nil;
    self.build = item.versionString;
    self.resume = resume;
    if (self.ready) self.ready(item.displayVersionString.UTF8String);
}

- (BOOL)updater:(SPUUpdater *)updater willInstallUpdateOnQuit:(SUAppcastItem *)item
    immediateInstallationBlock:(void (^)(void))handler {
    [self offer:item resume:handler];
    return YES;
}

- (void)install {
    if (self.installing) return;
    self.installing = YES;
    if (self.resume) {
        void (^resume)(void) = self.resume;
        self.resume = nil;
        resume();
    } else if (self.updater.canCheckForUpdates && !self.updater.sessionInProgress) {
        // A previous abort invalidates its reply. Acquire a fresh one.
        [self.updater checkForUpdates];
    } else {
        [self abort:nil];
    }
}

- (void)abort:(NSError *)error {
    if (self.manual) {
        self.manual = NO;
        self.pending = nil;
        self.finished([error.domain isEqualToString:SUSparkleErrorDomain] && error.code == SUNoUpdateError);
        return;
    }
    if (!self.installing) return;
    self.installing = NO;
    self.resume = nil;
    BOOL cancelled = [error.domain isEqualToString:SUSparkleErrorDomain] &&
        error.code == SUInstallationCanceledError;
    if (self.ended) self.ended(cancelled);
}

- (void)updater:(SPUUpdater *)updater didAbortWithError:(NSError *)error {
    [self abort:error];
}

- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item state:(SPUUserUpdateState *)state
    reply:(void (^)(SPUUserUpdateChoice))reply {
    if (item.isInformationOnlyUpdate || item.isMajorUpgrade ||
        (self.installing && ![item.versionString isEqualToString:self.build])) {
        reply(SPUUserUpdateChoiceDismiss);
        [self abort:nil];
    } else if (self.installing) {
        reply(SPUUserUpdateChoiceInstall);
    } else if (self.manual && state.stage == SPUUserUpdateStageNotDownloaded) {
        self.pending = item;
        self.downloading(item.displayVersionString.UTF8String);
        reply(SPUUserUpdateChoiceInstall);
    } else if (state.stage == SPUUserUpdateStageNotDownloaded) {
        reply(SPUUserUpdateChoiceDismiss);
    } else {
        // An already downloaded update can still need authorization.
        // Do not proceed until the user explicitly requests the restart.
        [self offer:item resume:^{ reply(SPUUserUpdateChoiceInstall); }];
    }
}

- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    if (self.manual && self.pending) {
        [self offer:self.pending resume:^{ reply(SPUUserUpdateChoiceInstall); }];
        return;
    }
    reply(self.installing ? SPUUserUpdateChoiceInstall : SPUUserUpdateChoiceDismiss);
}

- (void)showUpdatePermissionRequest:(SPUUpdatePermissionRequest *)request
    reply:(void (^)(SUUpdatePermissionResponse *))reply {
    // The production bundle sets its automatic check policy explicitly.
    reply([[SUUpdatePermissionResponse alloc] initWithAutomaticUpdateChecks:NO sendSystemProfile:NO]);
}
- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))ack {
    [self abort:error];
    ack();
}
- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))ack {
    [self abort:error];
    ack();
}
- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)terminated
    retryTerminatingApplication:(void (^)(void))retry {}
- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))ack { ack(); }
- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancel {}
- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancel {}
- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)length {}
- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {}
- (void)showDownloadDidStartExtractingUpdate {}
- (void)showExtractionReceivedProgress:(double)progress {}
- (void)showUpdateReleaseNotesWithDownloadData:(SPUDownloadData *)data {}
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error {}
- (void)dismissUpdateInstallation {}
- (void)showUpdateInFocus {}
@end

static DispatchDriver *driver;

static BOOL startDriver(Prepared ready, Aborted ended) {
    driver = [DispatchDriver new];
    driver.ready = ready;
    driver.ended = ended;
    NSBundle *bundle = NSBundle.mainBundle;
    driver.updater = [[SPUUpdater alloc] initWithHostBundle:bundle applicationBundle:bundle
        userDriver:driver delegate:driver];
    NSError *error = nil;
    if ([driver.updater startUpdater:&error]) return YES;
    NSLog(@"Update startup failed (%@, %ld)", error.domain, (long)error.code);
    return NO;
}

void dispatch_updates_start(Prepared ready, Aborted ended) {
    dispatch_async(dispatch_get_main_queue(), ^{ startDriver(ready, ended); });
}
void dispatch_updates_check(Prepared downloading, void (*finished)(bool)) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!driver.updater.canCheckForUpdates || driver.updater.sessionInProgress ||
            driver.manual || driver.installing || driver.resume) {
            finished(false);
            return;
        }
        driver.downloading = downloading;
        driver.finished = finished;
        driver.manual = YES;
        [driver.updater checkForUpdates];
    });
}

void dispatch_updates_install(void) {
    dispatch_async(dispatch_get_main_queue(), ^{ [driver install]; });
}

__attribute__((constructor)) static void verifyUpdater(void) {
    @autoreleasepool {
        NSArray *args = NSProcessInfo.processInfo.arguments;
        if (args.count == 2 && [args[1] isEqualToString:@"--verify-updater-startup"]) {
            [NSApplication sharedApplication];
            if (!startDriver(NULL, NULL)) exit(EXIT_FAILURE);
            puts("Sparkle startup verified");
            exit(EXIT_SUCCESS);
        }
    }
}
