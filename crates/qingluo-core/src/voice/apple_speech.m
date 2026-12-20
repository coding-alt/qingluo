#import <Foundation/Foundation.h>
#import <Speech/Speech.h>
#import <AVFoundation/AVFoundation.h>
#import <dispatch/dispatch.h>
#import <stdlib.h>
#import <string.h>

void ql_speech_free(char *p) { free(p); }

static void set_err(char **err, NSString *msg) {
    if (!err) return;
    const char *s = msg ? msg.UTF8String : "";
    *err = strdup(s ? s : "");
}

static NSString *locale_ns(const char *locale) {
    if (!locale || !*locale) return @"zh-CN";
    NSString *s = [NSString stringWithUTF8String:locale];
    return s ?: @"zh-CN";
}

// 0 = authorized, 1 = denied/restricted, 2 = timeout
static int wait_auth(int64_t timeout_ms) {
    SFSpeechRecognizerAuthorizationStatus st = [SFSpeechRecognizer authorizationStatus];
    if (st == SFSpeechRecognizerAuthorizationStatusAuthorized) return 0;
    if (st == SFSpeechRecognizerAuthorizationStatusDenied || st == SFSpeechRecognizerAuthorizationStatusRestricted) return 1;
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
        (void)status;
        dispatch_semaphore_signal(sem);
    }];
    int64_t wait = timeout_ms > 0 ? timeout_ms : 120000;
    dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, wait * (int64_t)NSEC_PER_MSEC);
    if (dispatch_semaphore_wait(sem, deadline) != 0) return 2;
    st = [SFSpeechRecognizer authorizationStatus];
    return st == SFSpeechRecognizerAuthorizationStatusAuthorized ? 0 : 1;
}

int32_t ql_speech_authorize(int64_t timeout_ms, char **err) {
    @autoreleasepool {
        int r = wait_auth(timeout_ms);
        if (r == 0) return 0;
        if (r == 2) set_err(err, @"等待语音识别授权超时，请到「系统设置 → 隐私与安全性 → 语音识别」检查权限。");
        else set_err(err, @"语音识别权限被拒绝，请到「系统设置 → 隐私与安全性 → 语音识别」开启「轻落」的开关。");
        return -1;
    }
}

int32_t ql_speech_is_available(const char *locale) {
    @autoreleasepool {
        SFSpeechRecognizer *rec = [[SFSpeechRecognizer alloc] initWithLocale:[NSLocale localeWithLocaleIdentifier:locale_ns(locale)]];
        return (rec != nil && rec.isAvailable) ? 1 : 0;
    }
}

// Returns 0 on success, -1 on error, -2 when on-device recognition is unsupported.
static int run_once(NSURL *url, SFSpeechRecognizer *rec, BOOL on_device, int64_t timeout_ms, char **out_text, char **err) {
    SFSpeechURLRecognitionRequest *req = [[SFSpeechURLRecognitionRequest alloc] initWithURL:url];
    req.shouldReportPartialResults = NO;
    req.taskHint = SFSpeechRecognitionTaskHintDictation;
    if (on_device) {
        if (@available(macOS 10.15, *)) {
            if (!rec.supportsOnDeviceRecognition) return -2;
            req.requiresOnDeviceRecognition = YES;
        } else {
            return -2;
        }
    }
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    __block BOOL done = NO;
    __block NSString *text = nil;
    __block NSError *taskErr = nil;
    __block SFSpeechRecognitionTask *task = nil;
    task = [rec recognitionTaskWithRequest:req resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
        if (result) {
            NSString *t = result.bestTranscription.formattedString;
            if (t) text = t;
            if (result.isFinal && !done) {
                done = YES;
                dispatch_semaphore_signal(sem);
            }
        }
        if (error && !done) {
            taskErr = error;
            done = YES;
            dispatch_semaphore_signal(sem);
        }
    }];
    int64_t wait = timeout_ms > 0 ? timeout_ms : 60000;
    dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, wait * (int64_t)NSEC_PER_MSEC);
    if (dispatch_semaphore_wait(sem, deadline) != 0) {
        if (task) [task cancel];
        set_err(err, @"语音识别超时，请重试。");
        return -1;
    }
    if (taskErr) {
        set_err(err, [NSString stringWithFormat:@"语音识别失败：%@", taskErr.localizedDescription ?: @"未知错误"]);
        return -1;
    }
    if (out_text) *out_text = strdup((text ?: @"").UTF8String ?: "");
    return 0;
}

int32_t ql_speech_transcribe_file(const char *path, const char *locale, int64_t timeout_ms, char **out_text, char **err) {
    @autoreleasepool {
        if (out_text) *out_text = NULL;
        if (err) *err = NULL;
        if (!path || !*path) {
            set_err(err, @"缺少音频文件。");
            return -1;
        }
        NSString *p = [NSString stringWithUTF8String:path];
        NSURL *url = p ? [NSURL fileURLWithPath:p] : nil;
        if (!url || ![[NSFileManager defaultManager] fileExistsAtPath:url.path]) {
            set_err(err, @"找不到音频文件。");
            return -1;
        }
        int ar = wait_auth(timeout_ms > 0 ? timeout_ms : 60000);
        if (ar == 2) {
            set_err(err, @"等待语音识别授权超时，请到「系统设置 → 隐私与安全性 → 语音识别」检查权限。");
            return -1;
        }
        if (ar == 1) {
            set_err(err, @"语音识别权限被拒绝，请到「系统设置 → 隐私与安全性 → 语音识别」开启「轻落」的开关。");
            return -1;
        }
        SFSpeechRecognizer *rec = [[SFSpeechRecognizer alloc] initWithLocale:[NSLocale localeWithLocaleIdentifier:locale_ns(locale)]];
        if (!rec) {
            set_err(err, @"当前语言的语音识别不可用。");
            return -1;
        }
        BOOL can_device = NO;
        if (@available(macOS 10.15, *)) can_device = rec.supportsOnDeviceRecognition;
        if (can_device) {
            char *first_err = NULL;
            int r = run_once(url, rec, YES, timeout_ms, out_text, &first_err);
            if (r == 0) {
                if (first_err) free(first_err);
                return 0;
            }
            if (r != -2) {
                // On-device attempt failed: retry once with Apple's system recognizer (needs network).
                if (!rec.isAvailable) {
                    if (first_err) { set_err(err, [NSString stringWithUTF8String:first_err]); free(first_err); }
                    else set_err(err, @"语音识别服务暂不可用，请检查网络或系统语音识别设置。");
                    return -1;
                }
                int64_t retry_timeout = timeout_ms > 0 ? MIN(timeout_ms, 30000) : 30000;
                int r2 = run_once(url, rec, NO, retry_timeout, out_text, err);
                if (first_err) free(first_err);
                return r2 == 0 ? 0 : -1;
            }
            if (first_err) free(first_err);
        }
        if (!rec.isAvailable) {
            set_err(err, @"语音识别服务暂不可用，请检查网络或系统语音识别设置。");
            return -1;
        }
        return run_once(url, rec, NO, timeout_ms, out_text, err) == 0 ? 0 : -1;
    }
}
