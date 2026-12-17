// One owner-initiated reading. No background tracking or raw coordinates in Rust.
#import <CoreLocation/CoreLocation.h>
#import <Foundation/Foundation.h>
@interface MiniPlace : NSObject <CLLocationManagerDelegate>
@property(nonatomic, strong) CLLocationManager* manager;
@property(nonatomic) int result, lat, lon;
@end
@implementation MiniPlace
- (void)locationManager:(CLLocationManager*)m didUpdateLocations:(NSArray<CLLocation*>*)readings {
    CLLocation* fix = readings.lastObject;
    if (!fix || fix.horizontalAccuracy < 0 || fabs(fix.timestamp.timeIntervalSinceNow) > 600) return;
    self.lat = (int)lround(fix.coordinate.latitude * 100);
    self.lon = (int)lround(fix.coordinate.longitude * 100);
    self.result = 1;
    [m stopUpdatingLocation];
}
- (void)locationManager:(CLLocationManager*)m didFailWithError:(NSError*)error {
    if (error.code != kCLErrorLocationUnknown) self.result = -1;
}
- (void)locationManagerDidChangeAuthorization:(CLLocationManager*)m {
    switch (m.authorizationStatus) {
    case kCLAuthorizationStatusDenied:
    case kCLAuthorizationStatusRestricted:
        self.result = -1;
        break;
    case kCLAuthorizationStatusNotDetermined:
        [m requestWhenInUseAuthorization];
        break;
    default:
        [m startUpdatingLocation];
        break;
    }
}
@end
static MiniPlace* lookup;
void mini_locate(void) {
    [lookup.manager stopUpdatingLocation];
    lookup = [MiniPlace new];
    if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"NSLocationUsageDescription"]) {
        lookup.result = -1;
        return;
    }
    lookup.manager = [CLLocationManager new];
    lookup.manager.desiredAccuracy = kCLLocationAccuracyKilometer;
    lookup.manager.delegate = lookup;
}
int mini_place(int* lat, int* lon, int cancel) {
    int result = lookup.result;
    *lat = lookup.lat;
    *lon = lookup.lon;
    if (cancel || result) {
        [lookup.manager stopUpdatingLocation];
        lookup = nil;
    }
    return result;
}
