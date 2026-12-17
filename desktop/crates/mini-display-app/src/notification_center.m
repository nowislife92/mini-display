// The daemon submits banners from a worker thread. The tray owns the
// delegate for the lifetime of the app, including a notification launch.
#import <AppKit/AppKit.h>
#import <UserNotifications/UserNotifications.h>

@interface MDNotifications : NSObject <UNUserNotificationCenterDelegate>
@end

@implementation MDNotifications
- (void)userNotificationCenter:(UNUserNotificationCenter*)center
 didReceiveNotificationResponse:(UNNotificationResponse*)response
          withCompletionHandler:(void (^)(void))completion {
    (void)center;
    if ([response.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier] &&
        [response.notification.request.identifier hasPrefix:@"chat-"]) {
        dispatch_async(dispatch_get_main_queue(), ^{
            NSURL* app = [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:@"com.stablyai.orca"];
            if (app) {
                [NSWorkspace.sharedWorkspace openApplicationAtURL:app
                    configuration:NSWorkspaceOpenConfiguration.configuration completionHandler:nil];
            }
        });
    }
    completion();
}
@end

void md_notifications_start(void) {
    static MDNotifications* delegate;
    delegate = [MDNotifications new];
    UNUserNotificationCenter.currentNotificationCenter.delegate = delegate;
}

// Call on a change of visible episodes, and after a delivery completes.
// Filtering again in the callback protects chats arriving during a query.
static NSSet<NSString*>* pending;
bool md_chat_active(NSString* identifier) {
    @synchronized (MDNotifications.class) {
        return [pending containsObject:identifier];
    }
}

static void removeChats(NSArray<NSString*>* ids) {
    if (!ids.count) return;
    UNUserNotificationCenter* center = UNUserNotificationCenter.currentNotificationCenter;
    [center removePendingNotificationRequestsWithIdentifiers:ids];
    [center removeDeliveredNotificationsWithIdentifiers:ids];
}

void md_sync_chats(NSArray<NSString*>* identifiers) {
    NSMutableSet* gone;
    @synchronized (MDNotifications.class) {
        gone = [pending mutableCopy];
        pending = [NSSet setWithArray:identifiers];
        [gone minusSet:pending];
    }
    removeChats(gone.allObjects);
    // Reconcile leftovers after an app restart or a hide during delivery.
    [UNUserNotificationCenter.currentNotificationCenter getDeliveredNotificationsWithCompletionHandler:
        ^(NSArray<UNNotification*>* items) {
            NSMutableArray* obsolete = [NSMutableArray array];
            for (UNNotification* item in items) {
                NSString* key = item.request.identifier;
                if ([key hasPrefix:@"chat-"] && !md_chat_active(key)) [obsolete addObject:key];
            }
            removeChats(obsolete);
        }];
}

// Each request needs its own file. Notification Center takes ownership
// when accepted, so the icon in the project cache must never be passed in.
NSURL* md_attach_project(UNMutableNotificationContent* content, NSData* png) NS_RETURNS_RETAINED;
NSURL* md_attach_project(UNMutableNotificationContent* content, NSData* png) {
    NSString* file = [NSUUID.UUID.UUIDString stringByAppendingPathExtension:@"png"];
    NSURL* url = [NSURL fileURLWithPath:[NSTemporaryDirectory() stringByAppendingPathComponent:file]];
    if (![png writeToURL:url options:NSDataWritingWithoutOverwriting error:nil]) return nil;
    UNNotificationAttachment* icon = [UNNotificationAttachment attachmentWithIdentifier:@"project"
        URL:url options:nil error:nil];
    if (icon) content.attachments = @[icon];
    return url;
}

void md_release_project(NSURL* __attribute__((ns_consumed)) url) {
    if (url) [NSFileManager.defaultManager removeItemAtURL:url error:nil];
}
