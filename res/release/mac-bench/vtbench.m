// Read a local synthetic video as compressed samples. No playback, desktop,
// microphone, network, or user preferences. Output only aggregate statistics.
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <VideoToolbox/VideoToolbox.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

static double wall(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

static double process_seconds(void) {
    struct rusage u;
    if (getrusage(RUSAGE_SELF, &u)) return NAN;
    return u.ru_utime.tv_sec + u.ru_stime.tv_sec +
           (u.ru_utime.tv_usec + u.ru_stime.tv_usec) * 1e-6;
}

typedef struct {
    unsigned callbacks;
    OSStatus error;
    VTDecodeInfoFlags flags;
    size_t width, height;
    OSType pixel_format;
} Result;

static void output(void *ctx, void *ref, OSStatus status, VTDecodeInfoFlags flags,
                   CVImageBufferRef image, CMTime pts, CMTime duration) {
    (void)ctx; (void)pts; (void)duration;
    Result *r = ref;
    if (!r) return;
    r->callbacks++;
    r->flags |= flags;
    if (status) r->error = status;
    if (image) {
        r->width = CVPixelBufferGetWidth(image);
        r->height = CVPixelBufferGetHeight(image);
        r->pixel_format = CVPixelBufferGetPixelFormatType(image);
    }
}

static int compare(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static double pct(const double *values, size_t n, unsigned p) {
    return n ? values[(p * n + 99) / 100 - 1] : NAN;
}

static int fail(const char *step, long code) {
    fprintf(stderr, "FAIL step=%s code=%ld\n", step, code);
    return 2;
}

static int run(NSString *path, size_t expected, double fps, BOOL software) {
    const double demux_start = wall();
    AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:path] options:nil];
    NSArray<AVAssetTrack *> *tracks = [asset tracksWithMediaType:AVMediaTypeVideo];
    if (tracks.count != 1) return fail("video_tracks", tracks.count);
    AVAssetTrack *track = tracks.firstObject;
    if (fabs(track.nominalFrameRate - fps) > .1) return fail("source_fps", lround(track.nominalFrameRate));
    NSError *error = nil;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
    if (!reader) return fail("reader", error.code);
    // nil preserves avc1/hvc1 data and the container's format description.
    AVAssetReaderTrackOutput *compressed =
        [[AVAssetReaderTrackOutput alloc] initWithTrack:track outputSettings:nil];
    compressed.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:compressed]) return fail("add_output", 0);
    [reader addOutput:compressed];
    if (![reader startReading]) return fail("read_start", reader.error.code);

    // Retain samples only until this run completes. No disk or demux work
    // inside the measured interval. Refuse incomplete or non-CFR sources.
    NSMutableArray *samples = [NSMutableArray arrayWithCapacity:expected];
    double first_pts = 0;
    size_t bytes = 0, markers = 0;
    while (true) {
        CMSampleBufferRef next = [compressed copyNextSampleBuffer];
        if (!next) break;
        // AVAssetReader on Monterey can prepend an empty timing marker.
        // This is not a video frame. Still enforce the full frame count.
        if (CMSampleBufferGetNumSamples(next) == 0 && CMSampleBufferDataIsReady(next) &&
            !CMSampleBufferGetDataBuffer(next) && !CMSampleBufferGetFormatDescription(next) &&
            !CMSampleBufferGetImageBuffer(next) && CMSampleBufferGetTotalSampleSize(next) == 0) {
            markers++;
            CFRelease(next);
            continue;
        }
        [samples addObject:CFBridgingRelease(next)];
        CMSampleBufferRef sample = (__bridge CMSampleBufferRef)samples.lastObject;
        if (samples.count > expected || CMSampleBufferGetNumSamples(sample) != 1 ||
            CMSampleBufferGetImageBuffer(sample) || !CMSampleBufferDataIsReady(sample) ||
            !CMSampleBufferGetDataBuffer(sample) || !CMSampleBufferGetFormatDescription(sample))
            return fail("compressed_sample", samples.count);
        double t = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));
        if (samples.count == 1) first_pts = t;
        if (!isfinite(t) || fabs((t - first_pts) * fps - (double)(samples.count - 1)) > .05)
            return fail("pts_order", samples.count);
        bytes += CMSampleBufferGetTotalSampleSize(sample);
        if (bytes > 128 * 1024 * 1024) return fail("input_size", bytes);
    }
    if (reader.status != AVAssetReaderStatusCompleted) return fail("read", reader.error.code);
    if (samples.count != expected) return fail("sample_count", samples.count);
    const double demux_ms = (wall() - demux_start) * 1e3;
    CMVideoFormatDescriptionRef format = CMSampleBufferGetFormatDescription(
        (__bridge CMSampleBufferRef)samples.firstObject);
    CMVideoCodecType codec = CMFormatDescriptionGetMediaSubType(format);
    if (codec != kCMVideoCodecType_H264 && codec != kCMVideoCodecType_HEVC)
        return fail("codec", codec);
    const char *name = codec == kCMVideoCodecType_H264 ? "H264" : "H265";
    CMVideoDimensions size = CMVideoFormatDescriptionGetDimensions(format);
    const BOOL hw_possible = VTIsHardwareDecodeSupported(codec);
    NSDictionary *spec = @{
        (__bridge NSString *)kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder: (software ? @NO : @YES)
    };
    NSDictionary *dest = @{
        (__bridge NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)
    };
    VTDecompressionOutputCallbackRecord callbacks = {output, NULL};
    VTDecompressionSessionRef session = NULL;
    const double init_start = wall();
    OSStatus create = VTDecompressionSessionCreate(kCFAllocatorDefault, format,
        (__bridge CFDictionaryRef)spec, (__bridge CFDictionaryRef)dest, &callbacks, &session);
    if (create || !session) return fail("create_session", create);
    const double init_ms = (wall() - init_start) * 1e3;

    double *times = calloc(expected, sizeof(double));
    if (!times) {
        VTDecompressionSessionInvalidate(session);
        CFRelease(session);
        return fail("alloc", 0);
    }
    size_t good = 0, dropped = 0, late = 0, missing = 0, errors = 0, bad_image = 0;
    OSStatus first_error = 0;
    double first_ms = NAN, sum = 0;
    const double cpu0 = process_seconds(), start = wall();
    for (size_t i = 0; i < expected; i++) {
        CMSampleBufferRef sample = (__bridge CMSampleBufferRef)samples[i];
        Result result = {0};
        VTDecodeInfoFlags flags = 0;
        // No asynchronous or temporal flags. The output callback completes
        // before this call returns. Every sample contains exactly one frame.
        const double before = wall();
        OSStatus status = VTDecompressionSessionDecodeFrame(session, sample, 0, &result, &flags);
        const double ms = (wall() - before) * 1e3;
        if (status || result.error) {
            errors++;
            if (!first_error) first_error = status ? status : result.error;
        } else if ((flags | result.flags) & kVTDecodeInfo_FrameDropped) {
            dropped++;
        } else if (result.callbacks != 1) {
            missing++;
        } else if (result.width != (size_t)size.width || result.height != (size_t)size.height ||
                   result.pixel_format != kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange) {
            bad_image++;
        } else {
            if (i == 0) first_ms = ms;
            if (ms > 1000. / fps) late++;
            times[good++] = ms;
            sum += ms;
        }
    }
    const double sec = wall() - start, cpu = process_seconds() - cpu0;
    CFTypeRef value = NULL;
    OSStatus query = VTSessionCopyProperty(session,
        kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, NULL, &value);
    const char *used = "unknown";
    if (!query && value && CFGetTypeID(value) == CFBooleanGetTypeID())
        used = CFBooleanGetValue((CFBooleanRef)value) ? "yes" : "no";
    if (value) CFRelease(value);
    VTDecompressionSessionInvalidate(session);
    CFRelease(session);
    qsort(times, good, sizeof(double), compare);
    printf("codec=%s width=%d height=%d fps_input=%.3f bytes=%zu mode=%s hw_possible=%d "
           "hw_used=%s hw_query=%d markers=%zu input=%zu ok=%zu failed=%zu dropped=%zu errors=%zu "
           "callback_mismatch=%zu bad_image=%zu first_error=%d demux_ms=%.3f setup_ms=%.3f "
           "elapsed_s=%.6f fps_decoded=%.3f cpu_pct=%.2f first_ms=%.3f mean_ms=%.3f "
           "p50_ms=%.3f p95_ms=%.3f p99_ms=%.3f max_ms=%.3f over_budget=%zu\n",
           name, (int)size.width, (int)size.height, fps, bytes, software ? "software" : "auto",
           (int)hw_possible, used, (int)query, markers, expected, good, expected-good, dropped, errors,
           missing, bad_image, (int)first_error, demux_ms, init_ms, sec, good/sec, 100.*cpu/sec,
           first_ms, good ? sum/good : NAN, pct(times,good,50), pct(times,good,95),
           pct(times,good,99), pct(times,good,100), late);
    free(times);
    return good == expected ? 0 : 1;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 2 || argc > 5 || (argc == 5 && strcmp(argv[4], "--software"))) {
            fprintf(stderr, "usage: vtbench input.mp4 [frames=480 [fps=60 [--software]]]\n");
            return 2;
        }
        long frames = argc >= 3 ? strtol(argv[2], NULL, 10) : 480;
        double fps = argc >= 4 ? strtod(argv[3], NULL) : 60;
        if (frames < 1 || frames > 10000 || !isfinite(fps) || fps <= 0 || fps > 240)
            return fail("arguments", 0);
        return run([NSString stringWithUTF8String:argv[1]], (size_t)frames, fps, argc == 5);
    }
}
