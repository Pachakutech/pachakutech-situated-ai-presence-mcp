// One RGBA NvBufSurface, exported as a single fd.
// This program does not open the peer socket and does not start the sensor.
// Run it on the board after layer-shell and screencopy have bound, and
// before the peer socket is exercised. The board table records whether
// import_dmabuf accepted the fd. A no stops the zero-copy commit on this
// image. This commit has no CPU-map crossing.

#include <nvbufsurface.h>

#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main() {
    NvBufSurfaceCreateParams params;
    NvBufSurface *surf = 0;
    memset(&params, 0, sizeof(params));
    params.width = 64;
    params.height = 64;
    params.colorFormat = NVBUF_COLOR_FORMAT_RGBA;
    params.layout = NVBUF_LAYOUT_PITCH;
    params.memType = NVBUF_MEM_SURFACE_ARRAY;
    if (NvBufSurfaceCreate(&surf, 1, &params) != 0 || !surf || surf->batchSize < 1 || !surf->surfaceList) {
        fprintf(stderr, "[argus] nvmap probe could not allocate an RGBA surface\n");
        return 1;
    }
    int fd = (int)surf->surfaceList[0].bufferDesc;
    unsigned stride = surf->surfaceList[0].planeParams.pitch[0];
    printf("nvmap fd %d 64x64 stride %u format ABGR8888\n", fd, stride);
    fflush(stdout);
    pause();
    NvBufSurfaceDestroy(surf);
    return 0;
}
