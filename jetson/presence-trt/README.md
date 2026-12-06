# presence-trt

The TensorRT reader. `PRESENCE_SCREEN_TEXT=trt` makes the `screen-text`
thread dlopen this library and post the same columns Tesseract posts.
The shim is compiled on the board. `npm run build:daemon` does not
compile it. The daemon does not link `libcudart` and does not dlopen
`libnvinfer`.

`PRESENCE_TRT_LIB` is the library path. Unset, the daemon loads
`libpresence_trt.so`. `PRESENCE_TRT_ENGINE` is the engine file.
`PRESENCE_TRT_ALPHABET` is a UTF-8 file, one character per line, line 1
meaning id 1. `PRESENCE_TRT_CTC=1` collapses repeated ids and drops id
`0` before that lookup. `PRESENCE_TRT_DEADLINE_MS` defaults to 500.
The shim reads it. Still busy at that deadline, `trt_infer` returns 1
and the daemon stays on Tesseract for the life of the process.

JetPack 5, 6, or 7. The headers on the board win. TensorRT 8 keeps the
binding index calls. TensorRT 10 uses the tensor names. The names are
`images`, `boxes`, `scores`, and `label_ids`. `images` is float
`1×3×H×W`, RGB, 0–1. A different binding dump is a one-function change
in `shim.cpp`. DLA is an engine-build choice. This library has no
device flag.

```bash
g++ -O2 -std=c++17 -shared -fPIC -o libpresence_trt.so shim.cpp -lnvinfer -lcudart
```

Put `libpresence_trt.so` on the library path, or set `PRESENCE_TRT_LIB`
to that file. The captured frame is packed on the CPU into the network
tensor and uploaded. The daemon maps boxes back into the capture.
There is no second Tesseract pass beside a successful read.
