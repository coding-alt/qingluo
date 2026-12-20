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
        if (!rec.supportsOnDeviceRecognition) return -2;
        req.requiresOnDeviceRecognition = YES;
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
        BOOL can_device = rec.supportsOnDeviceRecognition;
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

// ---------- Streaming utterance recognition (SFSpeechAudioBufferRecognitionRequest) ----------

typedef void (*ql_speech_stream_cb)(void *ctx, const char *text, int is_final, const char *err);

@interface QLSpeechStream : NSObject
@property (nonatomic, strong) dispatch_queue_t queue;
@property (nonatomic, strong) SFSpeechRecognizer *recognizer;
@property (nonatomic, strong) SFSpeechAudioBufferRecognitionRequest *request;
@property (nonatomic, strong) SFSpeechRecognitionTask *task;
@property (nonatomic, strong) AVAudioFormat *format;
@property (nonatomic, assign) ql_speech_stream_cb cb;
@property (nonatomic, assign) void *ctx;
@property (nonatomic, copy) NSString *lastPartial;
@property (nonatomic, assign) BOOL finalDelivered;
@property (nonatomic, assign) BOOL destroyed;
@property (nonatomic, assign) int fallbackGeneration;
@end

@implementation QLSpeechStream

- (void)finishWithFinal:(BOOL)hasText error:(NSString *)errMsg {
    if (self.destroyed || self.finalDelivered) return;
    self.finalDelivered = YES;
    if (self.cb == NULL) return;
    if (errMsg != nil) {
        self.cb(self.ctx, NULL, 0, errMsg.UTF8String);
    } else if (hasText) {
        NSString *t = self.lastPartial ?: @"";
        self.cb(self.ctx, t.UTF8String, 1, NULL);
    } else {
        self.cb(self.ctx, "", 1, NULL);
    }
}

- (void)handleResultLocked:(SFSpeechRecognitionResult *)result error:(NSError *)error {
    if (self.destroyed) return;
    if (result != nil) {
        NSString *text = [result.bestTranscription.formattedString stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
        if (text.length > 0 && ![text isEqualToString:self.lastPartial]) {
            self.lastPartial = text;
            if (!self.finalDelivered && self.cb != NULL) {
                self.cb(self.ctx, text.UTF8String, 0, NULL);
            }
        }
        if (result.isFinal) {
            [self finishWithFinal:YES error:nil];
        }
        return;
    }
    if (error != nil && !self.finalDelivered) {
        NSString *domain = error.domain ?: @"";
        NSInteger code = error.code;
        if ([domain isEqualToString:@"kAFAssistantErrorDomain"] && (code == 1110 || code == 203)) {
            // No speech detected / task ended: deliver whatever was recognized (possibly empty).
            [self finishWithFinal:YES error:nil];
        } else if (self.lastPartial.length > 0) {
            // Keep what we already recognized instead of discarding a good partial result.
            [self finishWithFinal:YES error:nil];
        } else {
            NSString *msg = [NSString stringWithFormat:@"语音识别失败：%@", error.localizedDescription ?: @"未知错误"];
            [self finishWithFinal:NO error:msg];
        }
    }
}

- (void)feedData:(NSData *)data {
    if (self.destroyed || self.finalDelivered || self.request == nil) return;
    NSUInteger frames = data.length / sizeof(float);
    if (frames == 0) return;
    AVAudioPCMBuffer *buf = [[AVAudioPCMBuffer alloc] initWithPCMFormat:self.format frameCapacity:(AVAudioFrameCount)frames];
    if (buf == nil || buf.floatChannelData == NULL) return;
    buf.frameLength = (AVAudioFrameCount)frames;
    memcpy(buf.floatChannelData[0], data.bytes, frames * sizeof(float));
    @try {
        [self.request appendAudioPCMBuffer:buf];
    } @catch (NSException *ex) {
        (void)ex;
    }
}

- (void)requestEndAudio {
    if (self.destroyed || self.finalDelivered) return;
    if (self.request != nil) {
        @try {
            [self.request endAudio];
        } @catch (NSException *ex) { (void)ex; }
    }
    int gen = ++self.fallbackGeneration;
    __weak QLSpeechStream *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.2 * NSEC_PER_SEC)), self.queue, ^{
        QLSpeechStream *s = weakSelf;
        if (s == nil || s.destroyed || s.finalDelivered || s.fallbackGeneration != gen) return;
        [s finishWithFinal:YES error:nil];
    });
}

- (void)destroyOnQueue {
    if (self.destroyed) return;
    self.destroyed = YES;
    self.fallbackGeneration += 1;
    if (self.task != nil) {
        @try { [self.task cancel]; } @catch (NSException *ex) { (void)ex; }
        self.task = nil;
    }
    if (self.request != nil) {
        @try { [self.request endAudio]; } @catch (NSException *ex) { (void)ex; }
        self.request = nil;
    }
    self.cb = NULL;
    self.ctx = NULL;
}

@end

void *ql_speech_stream_create(const char *locale, ql_speech_stream_cb cb, void *ctx, char **err) {
    @autoreleasepool {
        if (err) *err = NULL;
        SFSpeechRecognizerAuthorizationStatus st = [SFSpeechRecognizer authorizationStatus];
        if (st != SFSpeechRecognizerAuthorizationStatusAuthorized) {
            if (st == SFSpeechRecognizerAuthorizationStatusNotDetermined) {
                set_err(err, @"语音识别尚未授权。");
            } else {
                set_err(err, @"语音识别权限被拒绝，请到「系统设置 → 隐私与安全性 → 语音识别」开启「轻落」的开关。");
            }
            return NULL;
        }
        SFSpeechRecognizer *rec = [[SFSpeechRecognizer alloc] initWithLocale:[NSLocale localeWithLocaleIdentifier:locale_ns(locale)]];
        if (!rec || !rec.isAvailable) {
            set_err(err, @"语音识别服务暂不可用，请检查网络或系统语音识别设置。");
            return NULL;
        }
        QLSpeechStream *s = [[QLSpeechStream alloc] init];
        s.queue = dispatch_queue_create("com.qingluo.speech-stream", DISPATCH_QUEUE_SERIAL);
        s.recognizer = rec;
        s.cb = cb;
        s.ctx = ctx;
        s.format = [[AVAudioFormat alloc] initWithCommonFormat:AVAudioPCMFormatFloat32 sampleRate:16000 channels:1 interleaved:NO];
        SFSpeechAudioBufferRecognitionRequest *req = [[SFSpeechAudioBufferRecognitionRequest alloc] init];
        req.shouldReportPartialResults = YES;
        req.taskHint = SFSpeechRecognitionTaskHintDictation;
        req.requiresOnDeviceRecognition = NO;
        if ([req respondsToSelector:@selector(setAddsPunctuation:)]) {
            req.addsPunctuation = YES;
        }
        s.request = req;
        __weak QLSpeechStream *weakS = s;
        s.task = [rec recognitionTaskWithRequest:req resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
            QLSpeechStream *strong = weakS;
            if (strong == nil) return;
            dispatch_async(strong.queue, ^{
                [strong handleResultLocked:result error:error];
            });
        }];
        if (s.task == nil) {
            set_err(err, @"无法启动语音识别。");
            return NULL;
        }
        return (__bridge_retained void *)s;
    }
}

void ql_speech_stream_append(void *handle, const float *samples, int frames) {
    if (handle == NULL || samples == NULL || frames <= 0) return;
    QLSpeechStream *s = (__bridge QLSpeechStream *)handle;
    NSData *data = [NSData dataWithBytes:samples length:(NSUInteger)frames * sizeof(float)];
    dispatch_async(s.queue, ^{
        [s feedData:data];
    });
}

void ql_speech_stream_finish(void *handle) {
    if (handle == NULL) return;
    QLSpeechStream *s = (__bridge QLSpeechStream *)handle;
    dispatch_async(s.queue, ^{
        [s requestEndAudio];
    });
}

void ql_speech_stream_destroy(void *handle) {
    if (handle == NULL) return;
    QLSpeechStream *s = (__bridge_transfer QLSpeechStream *)handle;
    dispatch_sync(s.queue, ^{
        [s destroyOnQueue];
    });
}
