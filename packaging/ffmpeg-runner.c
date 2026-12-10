/*
 * Planeweaver's video decoder.
 *
 * A deliberately small front end to the trimmed FFmpeg libraries: open one
 * file, decode its video stream, scale and letterbox each frame to the
 * players' window size as BGRA, and write the frames to standard output,
 * paced by their own timestamps. Audio is never opened. It is a separate
 * process so a decoder crash cannot take the projector with it.
 *
 * Build it against the static libraries tools/dev/build-ffmpeg.sh produces:
 *
 *   cc -O2 -I$BUILD -o planeweaver-ffmpeg packaging/ffmpeg-runner.c \
 *      $BUILD/libavformat/libavformat.a $BUILD/libavcodec/libavcodec.a \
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
#include <libavutil/display.h>
#include <libavutil/imgutils.h>
#include <libavutil/time.h>
#include <libswscale/swscale.h>

static void fail(const char *what, int error)
{
    char text[AV_ERROR_MAX_STRING_SIZE] = {0};
    av_strerror(error, text, sizeof(text));
    fprintf(stderr, "planeweaver-ffmpeg: %s: %s\n", what, text);
    exit(1);
}

static int write_all(const uint8_t *bytes, size_t size)
{
    while (size > 0) {
        ssize_t written = write(STDOUT_FILENO, bytes, size);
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

/* Rotate a BGRA picture into the letterboxed frame. */
static void rotate_into(const uint8_t *source, int source_width,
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
            to[3] = from[3];
        }
    }
}

int main(int argc, char **argv)
{
    if (argc != 4) {
        fprintf(stderr, "usage: %s WIDTH HEIGHT FILE\n", argv[0]);
        return 2;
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

    const AVCodec *codec = NULL;
    int stream_index = av_find_best_stream(format, AVMEDIA_TYPE_VIDEO, -1, -1,
                                           &codec, 0);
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

    int rotation = display_rotation(stream);
    int display_width =
        (rotation == 90 || rotation == 270) ? decoder->height : decoder->width;
    int display_height =
        (rotation == 90 || rotation == 270) ? decoder->width : decoder->height;
    double aspect = (double)display_width / (double)display_height;
    int scaled_width = width;
    int scaled_height = (int)((double)width / aspect + 0.5);
    if (scaled_height > height) {
        scaled_height = height;
        scaled_width = (int)((double)height * aspect + 0.5);
    }
    if (scaled_width < 1 || scaled_height < 1)
        fail("the video has no picture", AVERROR_INVALIDDATA);
    int offset_x = (width - scaled_width) / 2;
    int offset_y = (height - scaled_height) / 2;

    /* A rotated picture is scaled to the swapped size first, then turned
     * into the letterboxed frame. */
    int pre_width = (rotation == 90 || rotation == 270) ? scaled_height
                                                        : scaled_width;
    int pre_height = (rotation == 90 || rotation == 270) ? scaled_width
                                                         : scaled_height;
    struct SwsContext *scale = sws_getContext(
        decoder->width, decoder->height, decoder->pix_fmt, pre_width,
        pre_height, AV_PIX_FMT_BGRA, SWS_BILINEAR, NULL, NULL, NULL);
    if (!scale)
        fail("could not prepare the scale", AVERROR(ENOMEM));

    size_t frame_size = (size_t)width * (size_t)height * 4u;
    uint8_t *frame = malloc(frame_size);
    uint8_t *pre_rotated = NULL;
    if (rotation != 0) {
        pre_rotated = malloc((size_t)pre_width * (size_t)pre_height * 4u);
        if (!pre_rotated)
            fail("could not allocate a frame", AVERROR(ENOMEM));
    }
    if (!frame)
        fail("could not allocate a frame", AVERROR(ENOMEM));

    AVPacket *packet = av_packet_alloc();
    AVFrame *picture = av_frame_alloc();
    if (!packet || !picture)
        fail("could not allocate the decoder's frames", AVERROR(ENOMEM));

    double first_stamp = -1.0;
    int64_t started = 0;
    unsigned long long frames = 0;
    int draining = 0;

    for (;;) {
        if (!draining) {
            error = av_read_frame(format, packet);
            if (error == AVERROR_EOF) {
                draining = 1;
                avcodec_send_packet(decoder, NULL);
            } else if (error < 0) {
                fail("could not read the video", error);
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
        if (error == AVERROR(EAGAIN))
            continue;
        if (error == AVERROR_EOF)
            break;
        if (error < 0)
            fail("the video decoder failed", error);

        int64_t stamp = picture->best_effort_timestamp;
        if (stamp != AV_NOPTS_VALUE) {
            double seconds = (double)stamp * av_q2d(stream->time_base);
            if (first_stamp < 0.0) {
                first_stamp = seconds;
                started = av_gettime_relative();
            } else {
                int64_t due = started +
                              (int64_t)((seconds - first_stamp) * 1000000.0);
                int64_t now = av_gettime_relative();
                if (due > now)
                    av_usleep((unsigned)(due - now));
            }
        }

        /* Letterbox: black everywhere, the picture in the middle. */
        for (size_t index = 0; index < frame_size; index += 4) {
            frame[index + 0] = 0;
            frame[index + 1] = 0;
            frame[index + 2] = 0;
            frame[index + 3] = 255;
        }
        uint8_t *destination = rotation == 0
                                   ? frame + ((size_t)offset_y * width + offset_x) * 4
                                   : pre_rotated;
        int destination_stride =
            rotation == 0 ? width * 4 : pre_width * 4;
        uint8_t *destination_data[4] = {destination, NULL, NULL, NULL};
        int destination_lines[4] = {destination_stride, 0, 0, 0};
        sws_scale(scale, (const uint8_t *const *)picture->data,
                  picture->linesize, 0, decoder->height, destination_data,
                  destination_lines);
        if (rotation != 0) {
            rotate_into(pre_rotated, pre_width, pre_height, frame, width,
                        scaled_width, scaled_height, offset_x, offset_y,
                        rotation);
        }
        if (write_all(frame, frame_size) != 0)
            break; /* the reader went away: the presentation stopped */
        frames++;
        av_frame_unref(picture);
    }

    free(pre_rotated);
    free(frame);
    av_frame_free(&picture);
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
