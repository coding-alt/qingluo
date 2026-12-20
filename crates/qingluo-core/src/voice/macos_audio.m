//! Native macOS audio engine: AVAudioEngine microphone capture with hardware voice
//! processing (acoustic echo cancellation) plus in-engine TTS playback through the same
//! output bus so the echo canceller has a reference signal. Used by live conversation.

#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <pthread.h>
#import <stdatomic.h>
#import <stdlib.h>
#import <string.h>

typedef void (*ql_audio_chunk_cb)(const float *samples, int frames, void *ctx);

static void ql_audio_set_err(char **err, NSString *msg) {
    if (!err) return;
    const char *s = msg ? msg.UTF8String : "";
    *err = strdup(s ? s : "");
}

void ql_audio_native_free(char *p) { free(p); }

@interface QLAudioNative : NSObject {
@public
    AVAudioEngine *engine;
    AVAudioPlayerNode *player;
    AVAudioConverter *converter;
    AVAudioFormat *sourceMonoFormat;
    AVAudioFormat *targetFormat;
    AVAudioFormat *playerFormat;
    AVAudioPCMBuffer *scheduledBuffer;
    ql_audio_chunk_cb cb;
    void *ctx;
    BOOL running;
    BOOL aecActive;
}
- (void)processTap:(AVAudioPCMBuffer *)inputBuffer;
@end

@implementation QLAudioNative

- (void)processTap:(AVAudioPCMBuffer *)inputBuffer {
    if (!running || self->cb == NULL || inputBuffer.frameLength == 0) return;
    AVAudioPCMBuffer *source = inputBuffer;
    AVAudioFormat *fmt = inputBuffer.format;
    if (fmt.channelCount > 1) {
        if (sourceMonoFormat == nil || sourceMonoFormat.sampleRate != fmt.sampleRate) {
            sourceMonoFormat = [[AVAudioFormat alloc] initWithCommonFormat:AVAudioPCMFormatFloat32
                                                                  sampleRate:fmt.sampleRate
                                                                    channels:1
                                                                 interleaved:NO];
            converter = nil;
        }
        AVAudioPCMBuffer *mono = [[AVAudioPCMBuffer alloc] initWithPCMFormat:sourceMonoFormat frameCapacity:inputBuffer.frameLength];
        if (mono == nil || inputBuffer.floatChannelData == NULL) return;
        mono.frameLength = inputBuffer.frameLength;
        float *src = inputBuffer.floatChannelData[0];
        float *dst = mono.floatChannelData[0];
        if (src == NULL || dst == NULL) return;
        memcpy(dst, src, (size_t)inputBuffer.frameLength * sizeof(float));
        source = mono;
    }
    if (converter == nil) {
        converter = [[AVAudioConverter alloc] initFromFormat:source.format toFormat:targetFormat];
        if (converter == nil) return;
    }
    double ratio = targetFormat.sampleRate / fmax(1.0, source.format.sampleRate);
    AVAudioFrameCount capacity = (AVAudioFrameCount)fmax(256.0, ceil((double)source.frameLength * ratio) + 64.0);
    AVAudioPCMBuffer *out = [[AVAudioPCMBuffer alloc] initWithPCMFormat:targetFormat frameCapacity:capacity];
    if (out == nil) return;
    __block BOOL supplied = NO;
    NSError *convError = nil;
    AVAudioConverterOutputStatus status = [converter convertToBuffer:out
                                                               error:&convError
                                                   withInputFromBlock:^AVAudioBuffer *(AVAudioPacketCount inNumberOfPackets, AVAudioConverterInputStatus *outStatus) {
        if (supplied) {
            *outStatus = AVAudioConverterInputStatus_NoDataNow;
            return nil;
        }
        supplied = YES;
        *outStatus = AVAudioConverterInputStatus_HaveData;
        return source;
    }];
    if (status == AVAudioConverterOutputStatus_Error || convError != nil || out.frameLength == 0) return;
    if (out.floatChannelData != NULL && self->cb != NULL) {
        self->cb(out.floatChannelData[0], (int)out.frameLength, self->ctx);
    }
}

@end

static dispatch_queue_t g_audio_queue = NULL;
static pthread_once_t g_audio_once = PTHREAD_ONCE_INIT;
static QLAudioNative *g_session = nil;
static _Atomic(int) g_running = 0;
static _Atomic(int) g_aec_active = 0;
static _Atomic(int64_t) g_current_token = 1000;
static _Atomic(int64_t) g_finished_token = 0;

static void init_audio_queue(void) {
    g_audio_queue = dispatch_queue_create("com.qingluo.native-audio", DISPATCH_QUEUE_SERIAL);
}

static dispatch_queue_t audio_queue(void) {
    pthread_once(&g_audio_once, init_audio_queue);
    return g_audio_queue;
}

static void teardown_on_queue(void) {
    QLAudioNative *s = g_session;
    if (s == nil) return;
    g_session = nil;
    s->running = NO;
    s->cb = NULL;
    s->ctx = NULL;
    @try {
        if (s->engine != nil) {
            [s->engine.inputNode removeTapOnBus:0];
            if (s->player != nil) [s->player stop];
            [s->engine stop];
        }
    } @catch (NSException *e) {
        (void)e;
    }
    s->engine = nil;
    s->player = nil;
    s->scheduledBuffer = nil;
    s->converter = nil;
    s->sourceMonoFormat = nil;
}

int32_t ql_audio_native_start(ql_audio_chunk_cb cb, void *ctx, int use_aec, int *out_aec, char **err) {
    __block int32_t rc = -1;
    __block int32_t aec = 0;
    __block NSString *message = nil;
    dispatch_sync(audio_queue(), ^{
        if (g_session != nil) {
            message = @"音频采集已在运行。";
            return;
        }
        QLAudioNative *s = [[QLAudioNative alloc] init];
        s->cb = cb;
        s->ctx = ctx;
        s->targetFormat = [[AVAudioFormat alloc] initWithCommonFormat:AVAudioPCMFormatFloat32
                                                            sampleRate:16000
                                                              channels:1
                                                         interleaved:NO];
        s->playerFormat = [[AVAudioFormat alloc] initWithCommonFormat:AVAudioPCMFormatFloat32
                                                            sampleRate:48000
                                                              channels:1
                                                         interleaved:NO];
        @try {
            AVAudioEngine *eng = [[AVAudioEngine alloc] init];
            AVAudioPlayerNode *player = [[AVAudioPlayerNode alloc] init];
            [eng attachNode:player];
            [eng connect:player to:eng.mainMixerNode format:s->playerFormat];
            s->engine = eng;
            s->player = player;

            AVAudioInputNode *input = eng.inputNode;
            if (use_aec) {
                @try {
                    NSError *vpError = nil;
                    BOOL vpOk = [input setVoiceProcessingEnabled:YES error:&vpError];
                    if (vpOk) {
                        input.voiceProcessingBypassed = NO;
                        input.voiceProcessingAGCEnabled = YES;
                        if ([input respondsToSelector:@selector(setVoiceProcessingOtherAudioDuckingConfiguration:)]) {
                            AVAudioVoiceProcessingOtherAudioDuckingConfiguration duck;
                            memset(&duck, 0, sizeof(duck));
                            duck.enableAdvancedDucking = NO;
                            duck.duckingLevel = AVAudioVoiceProcessingOtherAudioDuckingLevelMin;
                            input.voiceProcessingOtherAudioDuckingConfiguration = duck;
                        }
                        aec = 1;
                        s->aecActive = YES;
                    } else {
                        NSLog(@"轻落：语音处理回声消除不可用（%@），改用普通麦克风", vpError.localizedDescription ?: @"未知错误");
                        aec = 0;
                        s->aecActive = NO;
                    }
                } @catch (NSException *vp) {
                    NSLog(@"轻落：语音处理回声消除不可用（%@），改用普通麦克风", vp.reason ?: @"未知错误");
                    aec = 0;
                    s->aecActive = NO;
                }
            }

            AVAudioFormat *hwFormat = [input outputFormatForBus:0];
            if (hwFormat == nil || hwFormat.sampleRate <= 0 || hwFormat.channelCount == 0) {
                message = @"没有检测到可用的麦克风。";
                [eng stop];
                s->engine = nil;
                return;
            }
            __unsafe_unretained QLAudioNative *tapTarget = s;
            [input installTapOnBus:0 bufferSize:1024 format:hwFormat block:^(AVAudioPCMBuffer *buffer, AVAudioTime *when) {
                (void)when;
                if (tapTarget == nil) return;
                if (!atomic_load(&g_running) || !tapTarget->running) return;
                @try {
                    [tapTarget processTap:buffer];
                } @catch (NSException *e) {
                    (void)e;
                }
            }];
            [eng prepare];
            NSError *startError = nil;
            if (![eng startAndReturnError:&startError]) {
                message = [NSString stringWithFormat:@"无法启动音频：%@", startError.localizedDescription ?: @"未知错误"];
                [input removeTapOnBus:0];
                s->engine = nil;
                return;
            }
            s->running = YES;
            if (!player.isPlaying) [player play];
            g_session = s;
            rc = 0;
        } @catch (NSException *ex) {
            message = [NSString stringWithFormat:@"音频启动异常：%@", ex.reason ?: @"未知错误"];
            @try {
                if (s->engine != nil) {
                    [s->engine.inputNode removeTapOnBus:0];
                    [s->engine stop];
                }
            } @catch (NSException *ignore) { (void)ignore; }
            s->engine = nil;
            s->player = nil;
            rc = -1;
        }
    });
    if (out_aec != NULL) *out_aec = aec;
    if (rc == 0) {
        atomic_store(&g_current_token, 1000);
        atomic_store(&g_finished_token, 0);
        atomic_store(&g_aec_active, aec);
        atomic_store(&g_running, 1);
    } else {
        ql_audio_set_err(err, message ?: @"音频启动失败");
    }
    return rc;
}

void ql_audio_native_stop(void) {
    atomic_store(&g_running, 0);
    atomic_store(&g_aec_active, 0);
    atomic_fetch_add(&g_current_token, 1);
    dispatch_sync(audio_queue(), ^{
        teardown_on_queue();
    });
}

int32_t ql_audio_native_is_running(void) {
    return atomic_load(&g_running) ? 1 : 0;
}

int32_t ql_audio_native_aec_active(void) {
    return atomic_load(&g_aec_active) ? 1 : 0;
}

int64_t ql_audio_native_play(const float *samples, int frames, double sample_rate) {
    if (samples == NULL || frames <= 0 || sample_rate <= 0) return 0;
    if (!atomic_load(&g_running)) return 0;
    __block int64_t token = 0;
    dispatch_sync(audio_queue(), ^{
        QLAudioNative *s = g_session;
        if (s == nil || !s->running || s->player == nil) return;
        AVAudioPCMBuffer *buf = [[AVAudioPCMBuffer alloc] initWithPCMFormat:s->playerFormat
                                                              frameCapacity:(AVAudioFrameCount)frames];
        if (buf == nil || buf.floatChannelData == NULL) return;
        buf.frameLength = (AVAudioFrameCount)frames;
        memcpy(buf.floatChannelData[0], samples, (size_t)frames * sizeof(float));
        @try {
            [s->player stop];
            s->scheduledBuffer = buf;
            int64_t tok = atomic_fetch_add(&g_current_token, 1) + 1;
            atomic_store(&g_finished_token, 0);
            token = tok;
            [s->player scheduleBuffer:buf
                               atTime:nil
                              options:0
                    completionHandler:^{
                        int64_t cur = atomic_load(&g_current_token);
                        if (cur == tok) atomic_store(&g_finished_token, tok);
                    }];
            if (!s->player.isPlaying) [s->player play];
        } @catch (NSException *e) {
            (void)e;
            token = 0;
        }
    });
    return token;
}

int32_t ql_audio_native_play_finished(int64_t token) {
    if (!atomic_load(&g_running)) return -1;
    int64_t finished = atomic_load(&g_finished_token);
    int64_t current = atomic_load(&g_current_token);
    if (finished == token && current == token) return 1;
    if (current != token) return -1;
    return 0;
}

void ql_audio_native_stop_playback(void) {
    atomic_fetch_add(&g_current_token, 1);
    dispatch_async(audio_queue(), ^{
        QLAudioNative *s = g_session;
        if (s != nil && s->player != nil) {
            @try {
                [s->player stop];
            } @catch (NSException *e) { (void)e; }
            s->scheduledBuffer = nil;
        }
    });
}
