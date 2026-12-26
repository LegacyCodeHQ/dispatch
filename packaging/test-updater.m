#import "updater.m"
#include <assert.h>
@interface SampleRelease : NSObject
@end
@implementation SampleRelease
- (NSString *)displayVersionString { return @"0.1.2"; }
- (NSString *)versionString { return @"6"; }
- (BOOL)isInformationOnlyUpdate { return NO; }
@end
static int received, failed, runs;
static void ready(const char *version) {assert(strcmp(version,"0.1.2")==0); received++;}
static void ended(bool cancelled) {failed += cancelled ? 2 : 1;}
int main(void) {
    @autoreleasepool {
        DispatchDriver *driver=[DispatchDriver new];
        driver.ready=ready;
        driver.ended=ended;
        SUAppcastItem *release=(id)[SampleRelease new];
        assert([driver updater:(id)driver willInstallUpdateOnQuit:release immediateInstallationBlock:^{runs++;}]);
        assert(received==1 && !runs);
        [driver install];
        [driver install];
        assert(runs==1);
        [driver updater:(id)driver didAbortWithError:[NSError errorWithDomain:SUSparkleErrorDomain code:SUInstallationCanceledError userInfo:nil]];
        assert(failed==2);
        [driver updater:(id)driver didAbortWithError:[NSError errorWithDomain:SUSparkleErrorDomain code:SUInstallationCanceledError userInfo:nil]];
        assert(failed==2);
        puts("Prepared update, one-shot restart and cancellation verified");
    }
}
