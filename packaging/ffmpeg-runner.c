/*
 * Planeweaver's presentation decoder.
 *
 * A deliberately small front end to the trimmed FFmpeg libraries: open one
 * file, decode its video and its best audio stream, scale, turn and letterbox
 * each frame to the players' window size as BGRA, and write the frames to
 * standard output, paced by their own timestamps. When asked for sound, the
 * audio is resampled to 48 kHz stereo s16 and written to file descriptor 3 on
 * the same clock, so the picture and the sound leave this process together.
 * It is a separate process so a decoder crash cannot take the projector with
 * it.
 *
 *   planeweaver-ffmpeg WIDTH HEIGHT FILE [--rotate DEGREES] [--audio]
 *
 * Standard output, once at the start, before the first frame:
 *
 *   bytes 0..4    'P','W','M','D'
 *   bytes 4..8    protocol version, u32 little endian (1)
 *   bytes 8..16   the media's duration in seconds, f64 little endian, or a
 *                 negative number when the container does not know one
 *
 * Standard output, per frame:
 *
 *   bytes 0..4    'P','W','F','V'
 *   bytes 4..8    the frame's sequence number, little endian
 *   bytes 8..16   the frame's media time in seconds, f64 little endian
 *   bytes 16..    WIDTH*HEIGHT*4 BGRA bytes, opaque, letterboxed in black
 *
 * File descriptor 3, when --audio is given, once at the start:
 *
 *   bytes 0..4    'P','W','A','U'
 *   bytes 4..8    sample rate, u32 little endian (48000)
 *   bytes 8..10   channel count, u16 little endian (2, or 0 for no audio)
 *   bytes 10..12  format, u16 little endian (1 = s16 interleaved)
 *   bytes 12..16  reserved, zero
 *   bytes 16..24  the first sample's media time in seconds, f64 little endian
 *
 * and then the samples, s16 interleaved little endian, with no framing: the
 * stream is continuous from that first timestamp.
 *
 * Build it against the static libraries tools/dev/build-ffmpeg.sh produces:
 *
 *   cc -O2 -I$BUILD -o planeweaver-ffmpeg packaging/ffmpeg-runner.c \
 *      $BUILD/libavformat/libavformat.a $BUILD/libavcodec/libavcodec.a \
 *      $BUILD/libswresample/libswresample.a \
 *      $BUILD/libswscale/libswscale.a $BUILD/libavutil/libavutil.a \
 *      -lm -lpthread
 *
 * The source lives in this repository so the LGPL's relinking obligation is
 * met by shipping it, the FFmpeg source offer and this build line.
 */

#include <errno.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#define write _write
#ifndef STDOUT_FILENO
#define STDOUT_FILENO 1
#endif
#else
#include <unistd.h>
#endif

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/time.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

/* The sound's fixed shape. The application asks PipeWire for exactly this,
 * so nothing downstream resamples. */
#define SOUND_RATE 48000
#define SOUND_CHANNELS 2
#define SOUND_FORMAT AV_SAMPLE_FMT_S16
/* Ten milliseconds of sound per write: small enough that the picture is never
 * held up by a sound block, large enough that the loop is not syscall-bound. */
#define SOUND_BLOCK (SOUND_RATE / 100)
/* How far the sound is written ahead of the picture, in seconds.
 *
 * The application's device pulls in graph quanta; if the sound were written
 * exactly on the media clock the ring would be empty between two writes and
 * every quantum would start with a little silence. Writing it a lead ahead
 * keeps a cushion in the ring, and the application holds the picture back by
 * the same amount (it measures the ring and the device delay), so the two
 * leaves still meet. */
#define SOUND_LEAD 0.12

static void fail(const char *what, int error)
{
    char text[AV_ERROR_MAX_STRING_SIZE] = {0};
    av_strerror(error, text, sizeof(text));
    fprintf(stderr, "planeweaver-ffmpeg: %s: %s\n", what, text);
    exit(1);
}

static int write_all_to(int fd, const uint8_t *bytes, size_t size)
{
    while (size > 0) {
        ssize_t written = write(fd, bytes, size);
        if (written < 0) {
            if (errno == EINTR)
                continue;
            return -1;
        }
        bytes += written;
        size -= (size_t)written;
    }
    return 0;
}

static int write_all(const uint8_t *bytes, size_t size)
{
    return write_all_to(STDOUT_FILENO, bytes, size);
}

/* A clockwise angle in [0, 360). */
static double normalize_angle(double degrees)
{
    if (!isfinite(degrees))
        return 0.0;
    double angle = fmod(degrees, 360.0);
    if (angle < 0.0)
        angle += 360.0;
    return angle;
}

/* The presentation rotation a phone writes into its MP4, as 0/90/180/270
 * degrees clockwise. The framework reports counterclockwise, so the sign
 * flips here. A missing or singular matrix is no rotation. */
static int display_rotation(const AVStream *stream)
{
    const AVPacketSideData *side = av_packet_side_data_get(
        stream->codecpar->coded_side_data,
        stream->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    if (!side || side->size < 9 * (int)sizeof(int32_t))
        return 0;
    double angle = av_display_rotation_get((const int32_t *)side->data);
    if (isnan(angle))
        return 0;
    int clockwise = (int)llround(-angle) % 360;
    if (clockwise < 0)
        clockwise += 360;
    if (clockwise > 45 && clockwise < 135)
        return 90;
    if (clockwise >= 135 && clockwise < 225)
        return 180;
    if (clockwise >= 225 && clockwise < 315)
        return 270;
    return 0;
}

/* The size of the box a picture of w x h occupies when it is turned. It is
 * the same rule the application's RotatedFit applies, so a still and a video
 * cannot be framed differently. */
static void rotated_extent(double width, double height, double degrees,
                           double *out_width, double *out_height)
{
    if (degrees == 0.0 || degrees == 180.0) {
        *out_width = width;
        *out_height = height;
        return;
    }
    if (degrees == 90.0 || degrees == 270.0) {
        *out_width = height;
        *out_height = width;
        return;
    }
    double radians = degrees * M_PI / 180.0;
    double s = fabs(sin(radians));
    double c = fabs(cos(radians));
    *out_width = width * c + height * s;
    *out_height = width * s + height * c;
}

/* Letterbox geometry: the picture's rotated bounding box, scaled to fit the
 * frame and centred. Every value is in destination pixels. */
typedef struct {
    double scale;
    double extent_width;
    double extent_height;
    double offset_x;
    double offset_y;
    double degrees; /* the clockwise angle this fit was made for */
} Fit;

static Fit compute_fit(int source_width, int source_height, double degrees,
                       int frame_width, int frame_height)
{
    Fit fit;
    memset(&fit, 0, sizeof(fit));
    double bound_width;
    double bound_height;
    rotated_extent((double)source_width, (double)source_height, degrees,
                   &bound_width, &bound_height);
    double scale_x = (double)frame_width / bound_width;
    double scale_y = (double)frame_height / bound_height;
    fit.scale = scale_x < scale_y ? scale_x : scale_y;
    fit.extent_width = bound_width * fit.scale;
    fit.extent_height = bound_height * fit.scale;
    fit.offset_x = (frame_width - fit.extent_width) * 0.5;
    fit.offset_y = (frame_height - fit.extent_height) * 0.5;
    fit.degrees = degrees;
    return fit;
}

/* Move a destination pixel back into the source and turn it the other way.
 * It is the exact inverse of the application's RotatedFit::project, so the
 * two implementations agree by construction rather than by luck. */
static void unproject(const Fit *fit, int source_width, int source_height,
                      double x, double y, double *out_x, double *out_y)
{
    double radians = fit->degrees * M_PI / 180.0;
    double s = sin(radians);
    double c = cos(radians);
    double dx = (x - fit->offset_x - fit->extent_width * 0.5) / fit->scale;
    double dy = (y - fit->offset_y - fit->extent_height * 0.5) / fit->scale;
    *out_x = c * dx + s * dy + source_width * 0.5;
    *out_y = -s * dx + c * dy + source_height * 0.5;
}

/* Bilinear sample of one BGRA picture, clamped at the edges. */
static void sample_bgra(const uint8_t *source, int width, int height,
                        double x, double y, uint8_t out[4])
{
    if (x < 0.0)
        x = 0.0;
    if (y < 0.0)
        y = 0.0;
    if (x > width - 1)
        x = width - 1;
    if (y > height - 1)
        y = height - 1;
    int x0 = (int)floor(x);
    int y0 = (int)floor(y);
    int x1 = x0 + 1 < width ? x0 + 1 : width - 1;
    int y1 = y0 + 1 < height ? y0 + 1 : height - 1;
    double fx = x - x0;
    double fy = y - y0;
    const uint8_t *p00 = source + ((size_t)y0 * width + x0) * 4;
    const uint8_t *p10 = source + ((size_t)y0 * width + x1) * 4;
    const uint8_t *p01 = source + ((size_t)y1 * width + x0) * 4;
    const uint8_t *p11 = source + ((size_t)y1 * width + x1) * 4;
    for (int channel = 0; channel < 4; channel++) {
        double top = p00[channel] * (1.0 - fx) + p10[channel] * fx;
        double bottom = p01[channel] * (1.0 - fx) + p11[channel] * fx;
        double value = top * (1.0 - fy) + bottom * fy;
        out[channel] = (uint8_t)(value + 0.5);
    }
    out[3] = 255;
}

/* Fill the frame with opaque black: the letterbox is black, never a hole. */
static void clear_frame(uint8_t *frame, size_t frame_size)
{
    for (size_t index = 0; index < frame_size; index += 4) {
        frame[index + 0] = 0;
        frame[index + 1] = 0;
        frame[index + 2] = 0;
        frame[index + 3] = 255;
    }
}

/* Turn a nearest-quarter BGRA picture into the letterboxed frame. Exact: the
 * pre-scaled picture is copied pixel by pixel, so no blur is added to a
 * quarter turn. */
static void copy_quarters(const uint8_t *source, int source_width,
                          int source_height, uint8_t *frame, int frame_width,
                          int width, int height, int offset_x, int offset_y,
                          int rotation)
{
    for (int y = 0; y < height; y++) {
        for (int x = 0; x < width; x++) {
            int source_x;
            int source_y;
            if (rotation == 90) {
                source_x = y;
                source_y = source_height - 1 - x;
            } else if (rotation == 270) {
                source_x = source_width - 1 - y;
                source_y = x;
            } else {
                source_x = source_width - 1 - x;
                source_y = source_height - 1 - y;
            }
            const uint8_t *from =
                source + ((size_t)source_y * source_width + source_x) * 4;
            uint8_t *to =
                frame + ((size_t)(y + offset_y) * (size_t)frame_width +
                         (size_t)(x + offset_x)) *
                            4;
            to[0] = from[0];
            to[1] = from[1];
            to[2] = from[2];
            to[3] = 255;
        }
    }
}

/* An odd angle: resample the whole frame from the decoded BGRA picture. */
static void rotate_free(const uint8_t *source, int source_width,
                        int source_height, uint8_t *frame, int frame_width,
                        int frame_height, const Fit *fit, double degrees)
{
    Fit placed = *fit;
    placed.degrees = degrees;
    int left = (int)floor(placed.offset_x);
    int top = (int)floor(placed.offset_y);
    int right = (int)ceil(placed.offset_x + placed.extent_width);
    int bottom = (int)ceil(placed.offset_y + placed.extent_height);
    if (left < 0)
        left = 0;
    if (top < 0)
        top = 0;
    if (right > frame_width)
        right = frame_width;
    if (bottom > frame_height)
        bottom = frame_height;
    for (int y = top; y < bottom; y++) {
        for (int x = left; x < right; x++) {
            double source_x;
            double source_y;
            unproject(&placed, source_width, source_height, x + 0.5, y + 0.5,
                      &source_x, &source_y);
            /* Outside the picture is the letterbox: a rotated corner samples
             * past the source and must stay black, not repeat the edge. */
            if (source_x < 0.0 || source_y < 0.0 ||
                source_x > source_width || source_y > source_height)
                continue;
            uint8_t pixel[4];
            sample_bgra(source, source_width, source_height, source_x - 0.5,
                        source_y - 0.5, pixel);
            uint8_t *to =
                frame + ((size_t)y * (size_t)frame_width + (size_t)x) * 4;
            to[0] = pixel[0];
            to[1] = pixel[1];
            to[2] = pixel[2];
            to[3] = 255;
        }
    }
}

/* ---- the audio side ---- */

typedef struct {
    int present;
    int stream_index;
    AVCodecContext *decoder;
    SwrContext *resampler;
    AVRational time_base;
    /* The resampled sound not yet written, s16 interleaved. */
    uint8_t *pending;
    int pending_frames;
    int pending_capacity;
    /* The media time the first pending sample belongs to. */
    double pending_pts;
    /* Whether pending_pts has been anchored to the first decoded frame. */
    int pending_started;
    /* The media time of the very first sample, for the preamble. */
    double first_pts;
    int have_first_pts;
    /* The last timestamp seen, so a frame without one is placed after it. */
    double last_pts;
    int preamble_written;
} Audio;

/* Open the best audio stream, or report the file as silent.
 *
 * A file with no audio stream is normal: the preamble says it with no
 * channels and the application opens no output at all. */
static void audio_open(Audio *audio, AVFormatContext *format)
{
    memset(audio, 0, sizeof(*audio));
    audio->stream_index = -1;
    audio->pending_capacity = SOUND_BLOCK * 4;
    audio->pending = malloc((size_t)audio->pending_capacity);
    if (!audio->pending)
        fail("could not allocate the sound buffer", AVERROR(ENOMEM));

    const AVCodec *codec = NULL;
    int index = av_find_best_stream(format, AVMEDIA_TYPE_AUDIO, -1, -1, &codec, 0);
    if (index < 0)
        return;
    AVStream *stream = format->streams[index];
    AVCodecContext *decoder = avcodec_alloc_context3(codec);
    if (!decoder)
        fail("could not allocate the sound decoder", AVERROR(ENOMEM));
    int error = avcodec_parameters_to_context(decoder, stream->codecpar);
    if (error < 0)
        fail("could not read the sound parameters", error);
    error = avcodec_open2(decoder, codec, NULL);
    if (error < 0)
        fail("could not start the sound decoder", error);

    AVChannelLayout out_layout = AV_CHANNEL_LAYOUT_STEREO;
    SwrContext *resampler = NULL;
    error = swr_alloc_set_opts2(&resampler, &out_layout, SOUND_FORMAT, SOUND_RATE,
                                &decoder->ch_layout, decoder->sample_fmt,
                                decoder->sample_rate, 0, NULL);
    if (error < 0)
        fail("could not prepare the sound resampler", error);
    error = swr_init(resampler);
    if (error < 0)
        fail("could not start the sound resampler", error);

    audio->present = 1;
    audio->stream_index = index;
    audio->decoder = decoder;
    audio->resampler = resampler;
    audio->time_base = stream->time_base;
    /* The container already knows when the sound starts. Writing the
     * preamble now, rather than after the first decode, means the
     * application never waits on a byte that a broken audio stream would
     * never send. */
    if (stream->start_time != AV_NOPTS_VALUE) {
        audio->have_first_pts = 1;
        audio->first_pts = (double)stream->start_time * av_q2d(stream->time_base);
    }
}

/* Write the preamble the application reads before any sample. */
static void audio_write_preamble(Audio *audio)
{
    if (audio->preamble_written)
        return;
    audio->preamble_written = 1;
    uint8_t preamble[24];
    memset(preamble, 0, sizeof(preamble));
    memcpy(preamble, "PWAU", 4);
    uint32_t rate = SOUND_RATE;
    memcpy(preamble + 4, &rate, 4);
    uint16_t channels = audio->present ? SOUND_CHANNELS : 0;
    memcpy(preamble + 8, &channels, 2);
    uint16_t format = 1;
    memcpy(preamble + 10, &format, 2);
    double first = audio->have_first_pts ? audio->first_pts : 0.0;
    memcpy(preamble + 16, &first, 8);
    if (write_all_to(3, preamble, sizeof(preamble)) != 0)
        exit(0); /* the reader went away: the presentation stopped */
}

/* Write every whole block of sound whose moment has come, and return the
 * moment the next block is due (0 when nothing is queued).
 *
 * `started` is the wall clock at the first frame and `origin` the media time
 * it stands for. Both streams convert through that one anchor, which is what
 * keeps the file's own offset between the picture and the sound. */
static int64_t audio_emit_due(Audio *audio, int64_t started, double origin,
                              int64_t now_us)
{
    if (!audio->present || audio->pending_frames <= 0)
        return 0;
    audio_write_preamble(audio);
    const int bytes_per_frame = SOUND_CHANNELS * 2;
    for (;;) {
        int64_t due = started +
                      (int64_t)((audio->pending_pts - origin - SOUND_LEAD) *
                                1000000.0);
        if (due > now_us)
            return due;
        int frames = audio->pending_frames;
        if (frames > SOUND_BLOCK)
            frames = SOUND_BLOCK;
        if (frames <= 0)
            return 0;
        size_t bytes = (size_t)frames * bytes_per_frame;
        if (write_all_to(3, audio->pending, bytes) != 0)
            exit(0); /* the reader went away */
        memmove(audio->pending, audio->pending + bytes,
                (size_t)(audio->pending_frames - frames) * bytes_per_frame);
        audio->pending_frames -= frames;
        audio->pending_pts += (double)frames / SOUND_RATE;
    }
}

/* Sleep until `due` microseconds on the presentation's own clock.
 *
 * The wait is served in slices so the sound keeps leaving while the picture
 * waits: a slow file (a slide every second, say) would otherwise get a whole
 * second of sound in one burst when the next frame came, and the application
 * would have to hold the picture back by that burst to stay in sync. */
static void sleep_until_into(Audio *audio, int64_t started, double origin,
                             int64_t due)
{
    for (;;) {
        int64_t now = av_gettime_relative();
        if (now >= due)
            return;
        int64_t audio_due = audio_emit_due(audio, started, origin, now);
        int64_t until = due;
        if (audio_due > 0 && audio_due < until)
            until = audio_due;
        if (until > now)
            av_usleep((unsigned)(until - now));
    }
}

/* Sleep until `due` with no sound to keep going. */
static void sleep_until(int64_t due)
{
    int64_t now = av_gettime_relative();
    if (due > now)
        av_usleep((unsigned)(due - now));
}

/* Append the resampled sound for one decoded frame. */
static void audio_receive(Audio *audio, AVFrame *frame)
{
    if (!audio->present)
        return;
    double seconds = audio->last_pts;
    if (frame->best_effort_timestamp != AV_NOPTS_VALUE) {
        seconds = (double)frame->best_effort_timestamp * av_q2d(audio->time_base);
        if (seconds < audio->last_pts)
            seconds = audio->last_pts;
    }
    audio->last_pts = seconds;
    if (!audio->pending_started) {
        audio->pending_started = 1;
        audio->pending_pts = seconds;
    }
    if (!audio->have_first_pts) {
        audio->have_first_pts = 1;
        audio->first_pts = seconds;
        audio->pending_pts = seconds;
    }
    int out_frames = (int)av_rescale_rnd(
        swr_get_delay(audio->resampler, audio->decoder->sample_rate) +
            frame->nb_samples,
        SOUND_RATE, audio->decoder->sample_rate, AV_ROUND_UP);
    if (out_frames <= 0)
        return;
    size_t needed = (size_t)(audio->pending_frames + out_frames) *
                    SOUND_CHANNELS * 2;
    if ((int)needed > audio->pending_capacity) {
        uint8_t *grown = realloc(audio->pending, needed);
        if (!grown)
            fail("could not grow the sound buffer", AVERROR(ENOMEM));
        audio->pending = grown;
        audio->pending_capacity = (int)needed;
    }
    uint8_t *out[1] = {audio->pending + (size_t)audio->pending_frames *
                                         SOUND_CHANNELS * 2};
    int converted = swr_convert(audio->resampler, out, out_frames,
                                (const uint8_t **)frame->extended_data,
                                frame->nb_samples);
    if (converted < 0)
        fail("the sound resampler failed", converted);
    audio->pending_frames += converted;
}

int main(int argc, char **argv)
{
    double requested_rotation = 0.0;
    int want_audio = 0;
    if (argc < 4) {
        fprintf(stderr,
                "usage: %s WIDTH HEIGHT FILE [--rotate DEGREES] [--audio]\n",
                argv[0]);
        return 2;
    }
    for (int index = 4; index < argc; index++) {
        if (strcmp(argv[index], "--rotate") == 0 && index + 1 < argc) {
            requested_rotation = atof(argv[++index]);
        } else if (strcmp(argv[index], "--audio") == 0) {
            want_audio = 1;
        } else {
            fprintf(stderr, "planeweaver-ffmpeg: unknown argument: %s\n",
                    argv[index]);
            return 2;
        }
    }
#ifdef _WIN32
    /* Frames are bytes: without binary mode Windows would turn every 0x0a
     * into 0x0d 0x0a and shift every pixel after it. */
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    int width = atoi(argv[1]);
    int height = atoi(argv[2]);
    if (width < 2 || height < 2) {
        fprintf(stderr, "planeweaver-ffmpeg: the window size is not usable\n");
        return 2;
    }

    AVFormatContext *format = NULL;
    int error = avformat_open_input(&format, argv[3], NULL, NULL);
    if (error < 0)
        fail("could not open the file", error);
    error = avformat_find_stream_info(format, NULL);
    if (error < 0)
        fail("could not read the file's streams", error);

    Audio audio;
    if (want_audio)
        audio_open(&audio, format);
    else {
        memset(&audio, 0, sizeof(audio));
        audio.stream_index = -1;
    }

    const AVCodec *codec = NULL;
    int stream_index =
        av_find_best_stream(format, AVMEDIA_TYPE_VIDEO, -1, -1, &codec, 0);
    if (stream_index < 0)
        fail("the file has no video stream", stream_index);
    AVStream *stream = format->streams[stream_index];

    AVCodecContext *decoder = avcodec_alloc_context3(codec);
    if (!decoder)
        fail("could not allocate the decoder", AVERROR(ENOMEM));
    error = avcodec_parameters_to_context(decoder, stream->codecpar);
    if (error < 0)
        fail("could not read the video parameters", error);
    error = avcodec_open2(decoder, codec, NULL);
    if (error < 0)
        fail("could not start the video decoder", error);

    if (decoder->width < 1 || decoder->height < 1)
        fail("the video has no picture", AVERROR_INVALIDDATA);

    /* The file's own rotation (a phone's display matrix) is part of the same
     * clockwise angle: the picture the DM sees is turned by both. */
    int display = display_rotation(stream);
    double degrees = normalize_angle((double)display + requested_rotation);
    Fit fit = compute_fit(decoder->width, decoder->height, degrees, width,
                          height);
    fit.degrees = degrees;
    int quarter = degrees == 0.0 || degrees == 90.0 || degrees == 180.0 ||
                  degrees == 270.0;

    /* A quarter turn is scaled once and copied exactly; an odd angle is
     * resampled from the decoded picture, which has to be BGRA first. */
    int pre_width = (int)ceil(fit.extent_width);
    int pre_height = (int)ceil(fit.extent_height);
    if (pre_width < 1)
        pre_width = 1;
    if (pre_height < 1)
        pre_height = 1;
    int offset_x = (width - pre_width) / 2;
    int offset_y = (height - pre_height) / 2;

    struct SwsContext *scale = NULL;
    uint8_t *pre_rotated = NULL;
    uint8_t *decoded_bgra = NULL;
    /* The picture is scaled to the size it has *before* it is turned: for a
     * quarter turn that is the destination extent with its sides swapped, so
     * the pixels are only moved, never resampled a second time. */
    int staged_width = pre_width;
    int staged_height = pre_height;
    if (degrees == 90.0 || degrees == 270.0) {
        staged_width = pre_height;
        staged_height = pre_width;
    }
    if (quarter) {
        scale = sws_getContext(decoder->width, decoder->height, decoder->pix_fmt,
                               staged_width, staged_height, AV_PIX_FMT_BGRA,
                               SWS_BILINEAR, NULL, NULL, NULL);
        if (!scale)
            fail("could not prepare the scale", AVERROR(ENOMEM));
        pre_rotated = malloc((size_t)staged_width * (size_t)staged_height * 4u);
        if (!pre_rotated)
            fail("could not allocate a frame", AVERROR(ENOMEM));
    } else {
        scale = sws_getContext(decoder->width, decoder->height, decoder->pix_fmt,
                               decoder->width, decoder->height, AV_PIX_FMT_BGRA,
                               SWS_BILINEAR, NULL, NULL, NULL);
        if (!scale)
            fail("could not prepare the scale", AVERROR(ENOMEM));
        decoded_bgra = malloc((size_t)decoder->width * decoder->height * 4u);
        if (!decoded_bgra)
            fail("could not allocate a frame", AVERROR(ENOMEM));
    }

    size_t frame_size = (size_t)width * (size_t)height * 4u;
    uint8_t *frame = malloc(frame_size);
    if (!frame)
        fail("could not allocate a frame", AVERROR(ENOMEM));
    clear_frame(frame, frame_size);

    /* The media's duration goes first, so the window's control bar can show
     * the fraction played from the container's own number instead of
     * guessing from how many frames have arrived. A container that does not
     * know its duration says so; the window then shows the elapsed time
     * alone rather than a made-up total. */
    double duration = -1.0;
    if (format->duration != AV_NOPTS_VALUE && format->duration > 0) {
        duration = (double)format->duration / (double)AV_TIME_BASE;
    } else if (stream->duration != AV_NOPTS_VALUE && stream->duration > 0 &&
               stream->time_base.num > 0 && stream->time_base.den > 0) {
        duration = (double)stream->duration * av_q2d(stream->time_base);
    }
    uint8_t info[16];
    uint32_t info_version = 1;
    memcpy(info, "PWMD", 4);
    memcpy(info + 4, &info_version, 4);
    memcpy(info + 8, &duration, 8);
    write_all(info, sizeof(info));

    /* The preamble goes first, always: a file with no audio stream answers
     * it with no channels, so the application is told "silent" instead of
     * waiting for a byte that never comes. */
    if (want_audio)
        audio_write_preamble(&audio);

    AVPacket *packet = av_packet_alloc();
    AVFrame *picture = av_frame_alloc();
    AVFrame *sound = av_frame_alloc();
    if (!packet || !picture || !sound)
        fail("could not allocate the decoder's frames", AVERROR(ENOMEM));

    /* One clock for the picture and the sound. `origin` is the media time
     * that wall clock stands for; every event is due at
     * `started + (media - origin)`. Using the container's own start, rather
     * than each stream's first frame, keeps the file's own offset between
     * the two streams: a film whose sound begins a second late still shows
     * its first second silently. */
    double origin = 0.0;
    if (format->start_time != AV_NOPTS_VALUE)
        origin = (double)format->start_time / (double)AV_TIME_BASE;
    double first_stamp = -1.0;
    int64_t started = av_gettime_relative();
    unsigned long long frames = 0;
    int draining = 0;

    for (;;) {
        if (!draining) {
            error = av_read_frame(format, packet);
            if (error == AVERROR_EOF) {
                draining = 1;
                avcodec_send_packet(decoder, NULL);
                if (audio.present)
                    avcodec_send_packet(audio.decoder, NULL);
            } else if (error < 0) {
                fail("could not read the file", error);
            } else if (packet->stream_index == audio.stream_index) {
                error = avcodec_send_packet(audio.decoder, packet);
                av_packet_unref(packet);
                if (error < 0 && error != AVERROR(EAGAIN))
                    fail("the sound decoder rejected a packet", error);
                for (;;) {
                    error = avcodec_receive_frame(audio.decoder, sound);
                    if (error == AVERROR(EAGAIN) || error == AVERROR_EOF)
                        break;
                    if (error < 0)
                        fail("the sound decoder failed", error);
                    audio_receive(&audio, sound);
                    av_frame_unref(sound);
                }
                /* Sound that is already due leaves now, so a long run of
                 * audio packets never overruns the pipe. */
                audio_emit_due(&audio, started, origin, av_gettime_relative());
                continue;
            } else if (packet->stream_index != stream_index) {
                av_packet_unref(packet);
                continue;
            } else {
                error = avcodec_send_packet(decoder, packet);
                av_packet_unref(packet);
                if (error < 0 && error != AVERROR(EAGAIN))
                    fail("the video decoder rejected a packet", error);
            }
        }

        error = avcodec_receive_frame(decoder, picture);
        if (error == AVERROR(EAGAIN)) {
            /* Nothing to draw yet: let the sound go out on its own clock. */
            int64_t due =
                audio_emit_due(&audio, started, origin, av_gettime_relative());
            if (due > 0)
                sleep_until(due);
            continue;
        }
        if (error == AVERROR_EOF)
            break;
        if (error < 0)
            fail("the video decoder failed", error);

        int64_t stamp = picture->best_effort_timestamp;
        double shown = origin;
        if (stamp != AV_NOPTS_VALUE) {
            shown = (double)stamp * av_q2d(stream->time_base);
            if (first_stamp < 0.0)
                first_stamp = shown;
        }
        /* The sound due before this frame's moment leaves first, then the
         * frame waits for its own deadline: both are on one clock, so
         * neither can run ahead of the other. */
        int64_t due = started + (int64_t)((shown - origin) * 1000000.0);
        if (audio.present)
            sleep_until_into(&audio, started, origin, due);
        else
            sleep_until(due);
        audio_emit_due(&audio, started, origin, av_gettime_relative());

        /* Letterbox: black everywhere, the picture in the middle. */
        clear_frame(frame, frame_size);
        if (quarter) {
            uint8_t *destination =
                degrees == 0.0
                    ? frame + ((size_t)offset_y * width + offset_x) * 4
                    : pre_rotated;
            int destination_stride =
                degrees == 0.0 ? width * 4 : staged_width * 4;
            uint8_t *destination_data[4] = {destination, NULL, NULL, NULL};
            int destination_lines[4] = {destination_stride, 0, 0, 0};
            sws_scale(scale, (const uint8_t *const *)picture->data,
                      picture->linesize, 0, decoder->height, destination_data,
                      destination_lines);
            if (degrees != 0.0)
                copy_quarters(pre_rotated, staged_width, staged_height, frame,
                              width, pre_width, pre_height, offset_x, offset_y,
                              (int)degrees);
        } else {
            uint8_t *destination_data[4] = {decoded_bgra, NULL, NULL, NULL};
            int destination_lines[4] = {decoder->width * 4, 0, 0, 0};
            sws_scale(scale, (const uint8_t *const *)picture->data,
                      picture->linesize, 0, decoder->height, destination_data,
                      destination_lines);
            rotate_free(decoded_bgra, decoder->width, decoder->height, frame,
                        width, height, &fit, degrees);
        }

        uint64_t sequence = (uint64_t)frames;
        uint8_t header[16];
        memcpy(header, "PWFV", 4);
        memcpy(header + 4, &sequence, 8);
        memcpy(header + 8, &shown, 8);
        if (write_all(header, sizeof(header)) != 0)
            break; /* the reader went away: the presentation stopped */
        if (write_all(frame, frame_size) != 0)
            break;
        frames++;
        av_frame_unref(picture);
    }

    /* Drain the sound still queued, on its own clock, so the last moments of
     * a file are not cut off. */
    if (audio.present) {
        for (;;) {
            int64_t due = audio_emit_due(&audio, started, origin,
                                         av_gettime_relative());
            if (due == 0)
                break;
            sleep_until(due);
        }
    }

    free(pre_rotated);
    free(decoded_bgra);
    free(frame);
    free(audio.pending);
    if (audio.present) {
        swr_free(&audio.resampler);
        avcodec_free_context(&audio.decoder);
    }
    av_frame_free(&picture);
    av_frame_free(&sound);
    av_packet_free(&packet);
    sws_freeContext(scale);
    avcodec_free_context(&decoder);
    avformat_close_input(&format);

    if (frames == 0) {
        fprintf(stderr, "planeweaver-ffmpeg: the video had no picture\n");
        return 1;
    }
    return 0;
}
