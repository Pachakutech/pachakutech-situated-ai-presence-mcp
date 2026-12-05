// Argus peer. Compiled on the board against that board's JetPack headers.
// npm run build:daemon does not compile this file. The daemon does not
// link libargus or libnvbufsurface.
//
// Kind 2 is sent only after NvBufSurfTransform returns and
// NvBufSurfaceSyncForDevice has been attempted. A missing sync symbol
// logs once and the frame is still sent. The datagram is the frame description.

#include <Argus/Argus.h>
#include <EGLStream/EGLStream.h>
#include <EGLStream/NV/ImageNativeBuffer.h>

#include <nvbufsurface.h>
#include <nvbufsurftransform.h>

#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <vector>

extern "C" {
#include "pool.h"
#include "socket.h"
#include "wire.h"
}

static volatile sig_atomic_t g_stop = 0;

static void on_stop(int) {
    g_stop = 1;
}

static int sensor_index() {
    const char *text = getenv("PRESENCE_ARGUS_SENSOR");
    if (!text || !*text) {
        return 0;
    }
    char *end = 0;
    long value = strtol(text, &end, 10);
    if (end == text || *end != '\0' || value < 0 || value > 32) {
        return 0;
    }
    return (int)value;
}

static uint64_t monotonic_ns() {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ull + (uint64_t)ts.tv_nsec;
}

// dlsym so a board whose libnvbufsurface lacks the symbol still sends.
static void sync_rgba(NvBufSurface *surf) {
    typedef int (*SyncFn)(NvBufSurface *, int, int);
    static int looked = 0;
    static int logged = 0;
    static SyncFn fn = 0;
    if (!looked) {
        fn = (SyncFn)dlsym(RTLD_DEFAULT, "NvBufSurfaceSyncForDevice");
        looked = 1;
    }
    if (!fn) {
        if (!logged) {
            fprintf(stderr, "[argus] NvBufSurfaceSyncForDevice is missing; sending the frame\n");
            logged = 1;
        }
        return;
    }
    fn(surf, -1, -1);
}

static int transform_into(NvBufSurface *src, NvBufSurface *dst) {
    NvBufSurfTransformParams params;
    memset(&params, 0, sizeof(params));
    params.transform_flag = NVBUFSURF_TRANSFORM_FILTER;
    params.transform_flip = NvBufSurfTransform_None;
    params.transform_filter = NvBufSurfTransformInter_Nearest;
    // NvBufSurfTransform returns when the VIC transform has completed.
    return NvBufSurfTransform(src, dst, &params) == NvBufSurfTransformError_Success;
}

struct PoolSurface {
    NvBufSurface *surf;
    int fd;
    uint32_t stride;
};

static int alloc_rgba(uint32_t width, uint32_t height, PoolSurface *out) {
    NvBufSurfaceCreateParams params;
    NvBufSurface *surf = 0;
    memset(&params, 0, sizeof(params));
    memset(out, 0, sizeof(*out));
    params.width = width;
    params.height = height;
    params.colorFormat = NVBUF_COLOR_FORMAT_RGBA;
    params.layout = NVBUF_LAYOUT_PITCH;
    params.memType = NVBUF_MEM_SURFACE_ARRAY;
    if (NvBufSurfaceCreate(&surf, 1, &params) != 0 || !surf || surf->batchSize < 1 || !surf->surfaceList) {
        fprintf(stderr, "[argus] RGBA NvBufSurface allocation failed\n");
        return -1;
    }
    out->surf = surf;
    out->fd = (int)surf->surfaceList[0].bufferDesc;
    out->stride = surf->surfaceList[0].planeParams.pitch[0];
    if (out->fd < 0 || out->stride < width * 4) {
        NvBufSurfaceDestroy(surf);
        out->surf = 0;
        return -1;
    }
    return 0;
}

static void destroy_fd_surface(int fd) {
    NvBufSurface *surf = 0;
    if (fd < 0) {
        return;
    }
    if (NvBufSurfaceFromFd(fd, (void **)&surf) == 0 && surf) {
        NvBufSurfaceDestroy(surf);
    }
}

static void drain_releases(int fd, ArgusPool *pool, int *ack) {
    for (;;) {
        uint8_t bytes[ARGUS_DATAGRAM_LEN];
        int extra[4];
        int nextra = 0;
        int rc = argus_recv_datagram(fd, bytes, extra, 4, &nextra);
        int i;
        struct ArgusFields fields;
        for (i = 0; i < nextra; i++) {
            if (extra[i] >= 0) {
                close(extra[i]);
            }
        }
        if (rc == 0) {
            return;
        }
        if (rc < 0) {
            *ack = -1;
            return;
        }
        if (!argus_decode(bytes, ARGUS_DATAGRAM_LEN, &fields)) {
            continue;
        }
        if (fields.kind == ARGUS_KIND_RELEASE) {
            argus_pool_release(pool, fields.index);
        } else if (fields.kind == ARGUS_KIND_YIELD_ACK) {
            *ack = 1;
        }
    }
}

int main() {
    using namespace Argus;
    char path[108];
    int sock = -1;
    int logged_wait = 0;
    int sensor = sensor_index();
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_stop;
    sigaction(SIGINT, &sa, 0);
    sigaction(SIGTERM, &sa, 0);

    if (argus_resolve_path(path, sizeof(path)) != 0) {
        fprintf(stderr, "[argus] socket path does not fit\n");
        return 1;
    }
    while (!g_stop) {
        sock = argus_connect_path(path);
        if (sock >= 0) {
            break;
        }
        if (!logged_wait) {
            fprintf(stderr, "[argus] waiting for %s\n", path);
            logged_wait = 1;
        }
        sleep(1);
    }
    if (sock < 0) {
        return 0;
    }

    UniqueObj<CameraProvider> provider(CameraProvider::create());
    ICameraProvider *i_provider = interface_cast<ICameraProvider>(provider);
    if (!i_provider) {
        fprintf(stderr, "[argus] no camera provider\n");
        close(sock);
        return 1;
    }
    std::vector<CameraDevice *> devices;
    i_provider->getCameraDevices(&devices);
    if (sensor >= (int)devices.size()) {
        fprintf(stderr, "[argus] PRESENCE_ARGUS_SENSOR=%d is not present (%zu devices)\n", sensor, devices.size());
        close(sock);
        return 1;
    }
    UniqueObj<CaptureSession> session(i_provider->createCaptureSession(devices[sensor]));
    ICaptureSession *i_session = interface_cast<ICaptureSession>(session);
    if (!i_session) {
        fprintf(stderr, "[argus] no capture session\n");
        close(sock);
        return 1;
    }
    std::vector<SensorMode *> modes;
    ICameraProperties *props = interface_cast<ICameraProperties>(devices[sensor]);
    if (!props) {
        close(sock);
        return 1;
    }
    props->getAllSensorModes(&modes);
    if (modes.empty()) {
        fprintf(stderr, "[argus] sensor %d has no mode\n", sensor);
        close(sock);
        return 1;
    }
    ISensorMode *i_mode = interface_cast<ISensorMode>(modes[0]);
    Size2D<uint32_t> resolution = i_mode->getResolution();

    UniqueObj<OutputStreamSettings> stream_settings(i_session->createOutputStreamSettings(STREAM_TYPE_EGL));
    IEGLOutputStreamSettings *i_stream_settings = interface_cast<IEGLOutputStreamSettings>(stream_settings);
    if (!i_stream_settings) {
        close(sock);
        return 1;
    }
    i_stream_settings->setPixelFormat(PIXEL_FMT_YCbCr_420_888);
    i_stream_settings->setResolution(resolution);
    i_stream_settings->setMetadataEnable(true);
    UniqueObj<OutputStream> stream(i_session->createOutputStream(stream_settings.get()));
    UniqueObj<EGLStream::FrameConsumer> consumer(EGLStream::FrameConsumer::create(stream.get()));
    EGLStream::IFrameConsumer *i_consumer = interface_cast<EGLStream::IFrameConsumer>(consumer);
    if (!i_consumer) {
        fprintf(stderr, "[argus] no frame consumer\n");
        close(sock);
        return 1;
    }

    PoolSurface pool_surf[3];
    int fds[3];
    uint32_t width = resolution.width();
    uint32_t height = resolution.height();
    uint32_t stride = 0;
    for (int i = 0; i < 3; i++) {
        if (alloc_rgba(width, height, &pool_surf[i]) != 0) {
            close(sock);
            return 1;
        }
        fds[i] = pool_surf[i].fd;
        stride = pool_surf[i].stride;
    }

    struct ArgusFields started;
    uint8_t datagram[ARGUS_DATAGRAM_LEN];
    memset(&started, 0, sizeof(started));
    started.kind = ARGUS_KIND_STARTED;
    started.width = width;
    started.height = height;
    started.stride = stride;
    started.drm_format = ARGUS_DRM_ABGR8888;
    if (argus_encode(datagram, &started) < 0 || argus_send_datagram(sock, datagram, fds, 3) != 0) {
        fprintf(stderr, "[argus] kind 1 send failed\n");
        close(sock);
        return 1;
    }

    UniqueObj<Request> request(i_session->createRequest(CAPTURE_INTENT_PREVIEW));
    IRequest *i_request = interface_cast<IRequest>(request);
    if (!i_request || i_request->enableOutputStream(stream.get()) != STATUS_OK) {
        close(sock);
        return 1;
    }
    ISourceSettings *i_source = interface_cast<ISourceSettings>(i_request->getSourceSettings());
    if (i_source) {
        i_source->setSensorMode(modes[0]);
    }
    if (i_session->repeat(request.get()) != STATUS_OK) {
        fprintf(stderr, "[argus] repeat failed\n");
        close(sock);
        return 1;
    }

    ArgusPool *pool = argus_pool_new(3);
    uint32_t seq = 0;
    int ack = 0;
    fprintf(stderr, "[argus] publishing %ux%u stride %u on %s\n", width, height, stride, path);

    while (!g_stop && ack == 0) {
        drain_releases(sock, pool, &ack);
        if (ack != 0) {
            break;
        }
        UniqueObj<EGLStream::Frame> frame(i_consumer->acquireFrame(1000000000ull));
        if (!frame) {
            continue;
        }
        EGLStream::IFrame *i_frame = interface_cast<EGLStream::IFrame>(frame);
        if (!i_frame) {
            continue;
        }
        EGLStream::Image *image = i_frame->getImage();
        EGLStream::NV::IImageNativeBuffer *native =
            interface_cast<EGLStream::NV::IImageNativeBuffer>(image);
        if (!native) {
            continue;
        }
        Status status = STATUS_OK;
        int src_fd = native->createNvBuffer(
            resolution,
            NVBUF_COLOR_FORMAT_NV12,
            NVBUF_LAYOUT_PITCH,
            EGLStream::NV::ROTATION_0,
            &status);
        if (src_fd < 0 || status != STATUS_OK) {
            continue;
        }
        int log_drop = 0;
        int index = argus_pool_acquire(pool, &log_drop);
        if (index < 0) {
            if (log_drop) {
                fprintf(stderr, "%s\n", ARGUS_DROP_LINE);
            }
            destroy_fd_surface(src_fd);
            continue;
        }
        NvBufSurface *src = 0;
        if (NvBufSurfaceFromFd(src_fd, (void **)&src) != 0 || !src) {
            close(src_fd);
            argus_pool_release(pool, (unsigned)index);
            continue;
        }
        if (!transform_into(src, pool_surf[index].surf)) {
            NvBufSurfaceDestroy(src);
            argus_pool_release(pool, (unsigned)index);
            fprintf(stderr, "[argus] NvBufSurfTransform failed; dropping\n");
            continue;
        }
        NvBufSurfaceDestroy(src);
        sync_rgba(pool_surf[index].surf);
        struct ArgusFields frame_fields;
        memset(&frame_fields, 0, sizeof(frame_fields));
        frame_fields.kind = ARGUS_KIND_FRAME;
        frame_fields.width = width;
        frame_fields.height = height;
        frame_fields.stride = pool_surf[index].stride;
        frame_fields.drm_format = ARGUS_DRM_ABGR8888;
        frame_fields.index = (uint32_t)index;
        frame_fields.seq = ++seq;
        frame_fields.ts_ns = monotonic_ns();
        if (argus_encode(datagram, &frame_fields) < 0 || argus_send_datagram(sock, datagram, 0, 0) != 0) {
            argus_pool_release(pool, (unsigned)index);
            fprintf(stderr, "[argus] kind 2 send failed\n");
            break;
        }
    }

    i_session->stopRepeat();
    i_session->waitForIdle();
    if (ack == 0) {
        struct ArgusFields yielded;
        memset(&yielded, 0, sizeof(yielded));
        yielded.kind = ARGUS_KIND_YIELDED;
        if (argus_encode(datagram, &yielded) == ARGUS_DATAGRAM_LEN) {
            argus_send_datagram(sock, datagram, 0, 0);
        }
        while (ack == 0) {
            drain_releases(sock, pool, &ack);
            if (ack == 0) {
                usleep(20000);
            }
        }
    }
    if (ack == 1) {
        for (int i = 0; i < 3; i++) {
            if (pool_surf[i].surf) {
                NvBufSurfaceDestroy(pool_surf[i].surf);
            }
        }
    }
    argus_pool_free(pool);
    close(sock);
    return 0;
}
