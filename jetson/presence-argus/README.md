# presence-argus

The CSI camera peer. `PRESENCE_CAMERA=argus` makes the daemon bind
`argus.sock` and import this peer's buffers. The peer is compiled on the
board. `npm run build:daemon` does not compile it, and the daemon does not
link `libargus` or `libnvbufsurface`.

`PRESENCE_ARGUS_SENSOR` defaults to `0`. The peer reads it. The daemon does
not. The socket is `PRESENCE_ARGUS_SOCKET`, otherwise `argus.sock` beside
`presence.sock`.

JetPack 5, 6, or 7. The headers on the board win, because the R38
`NvBufSurface` structs differ from R35 and R36. JetPack 4 is not a target.

```bash
g++ -O2 -o /tmp/presence-argus peer.cpp pool.c wire.c socket.c \
  -I/usr/src/jetson_multimedia_api/include \
  -I/usr/src/jetson_multimedia_api/argus/include \
  -lnvbufsurface -lnvbufsurftransform -largus -lpthread -ldl
```

The pool and the datagram are plain C. The desktop test compiles those
without the JetPack headers.

Pixels are linear RGBA, one plane, `DRM_FORMAT_ABGR8888`. The peer
allocates three `NVBUF_COLOR_FORMAT_RGBA` pitch surfaces, transforms the
Argus frame into a free one, waits until `NvBufSurfTransform` returns, then
calls `NvBufSurfaceSyncForDevice`. A missing sync symbol logs once and the
frame is still sent. The datagram has no `sync_file`.

When all three buffers are held, the peer drops the sensor frame, sends
nothing, and does not wait. The first drop of a saturation logs
`[argus] no free buffer; dropping`.

## NvMap probe

`nvmap_probe.cpp` allocates one RGBA surface and prints its fd. It does not
open `argus.sock` and it does not start the sensor. Compile and run it on
the board after layer-shell and screencopy have bound, and before this peer
is started. Pass that fd to `import_dmabuf`. The board table records yes or
no. A no stops zero-copy on this image. There is no second crossing in this
commit.

```bash
g++ -O2 -o /tmp/nvmap_probe nvmap_probe.cpp \
  -I/usr/src/jetson_multimedia_api/include -lnvbufsurface
```
