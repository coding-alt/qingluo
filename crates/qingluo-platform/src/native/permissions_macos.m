#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <stdint.h>

// Returns 1 when authorized, 0 when not determined, -1 when denied/restricted.
int32_t ql_audio_authorization_status(void) {
    @autoreleasepool {
        AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        switch (st) {
            case AVAuthorizationStatusAuthorized: return 1;
            case AVAuthorizationStatusNotDetermined: return 0;
            case AVAuthorizationStatusDenied:
            case AVAuthorizationStatusRestricted:
            default: return -1;
        }
    }
}

// Triggers the macOS microphone permission prompt when status is not determined and waits for
// the user's answer (up to timeout_ms). Returns 1 if granted, 0 otherwise.
int32_t ql_audio_request_access(int64_t timeout_ms) {
    @autoreleasepool {
        AVAuthorizationStatus st = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (st == AVAuthorizationStatusAuthorized) return 1;
        if (st != AVAuthorizationStatusNotDetermined) return 0;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
            (void)granted;
            dispatch_semaphore_signal(sem);
        }];
        int64_t wait = timeout_ms > 0 ? timeout_ms : 60000;
        dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, wait * (int64_t)NSEC_PER_MSEC);
        if (dispatch_semaphore_wait(sem, deadline) != 0) return 0;
        return [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusAuthorized ? 1 : 0;
    }
}
