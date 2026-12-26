#import "updater.m"
#include <assert.h>
@interface SampleRelease : NSObject
@end
@implementation SampleRelease
- (NSString *)displayVersionString { return @"0.1.2"; }
- (NSString *)versionString { return @"6"; }
- (BOOL)isInformationOnlyUpdate { return NO; }
- (BOOL)isMajorUpgrade {return NO;}
- (SPUUserUpdateStage)stage { return SPUUserUpdateStageNotDownloaded; }
@end
static int downloads, results;
static void downloading(const char *version) { assert(strcmp(version,"0.1.2")==0); downloads++; }
static void finished(bool current) {results+=current ? 1 : 10;}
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
        driver.downloading=downloading;
        driver.finished=finished;
        driver.manual=YES;
        __block int accepted=0, relaunched=0;
        [driver showUpdateFoundWithAppcastItem:release state:(id)release reply:^(SPUUserUpdateChoice choice){
            assert(choice==SPUUserUpdateChoiceInstall); accepted++;
        }];
        assert(accepted==1 && downloads==1 && received==1);
        [driver showReadyToInstallAndRelaunch:^(SPUUserUpdateChoice choice){
            assert(choice==SPUUserUpdateChoiceInstall); relaunched++;
        }];
        assert(!relaunched && received==2 && !driver.manual);
        [driver install]; [driver install];
        assert(relaunched==1);
        [driver abort:nil];
        driver.manual=YES;
        [driver showUpdateNotFoundWithError:[NSError errorWithDomain:SUSparkleErrorDomain code:SUNoUpdateError userInfo:nil] acknowledgement:^{}];
        assert(results==1 && !driver.manual);
        driver.manual=YES;
        [driver showUpdaterError:[NSError errorWithDomain:NSURLErrorDomain code:-1 userInfo:nil] acknowledgement:^{}];
        [driver abort:nil];
        assert(results==11 && !driver.manual);
        puts("Prepared update, one-shot restart and cancellation verified");
    }
}
