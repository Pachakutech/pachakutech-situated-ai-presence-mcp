// TensorRT shim. Compiled on the board against that board's TensorRT and
// CUDA headers. npm run build:daemon does not compile this file. The daemon
// dlopens the resulting libpresence_trt.so and does not load libnvinfer itself.
//
// Input binding `images` is float 1x3xHxW, RGB, 0-1. Outputs are `boxes`
// float [N, 4], `scores` float [N], `label_ids` int32 [N, L]. The stream is
// the less urgent end of the device priority range. A poll that is still
// busy at PRESENCE_TRT_DEADLINE_MS (default 500) returns 1.

#include <NvInfer.h>
#include <cuda_runtime_api.h>

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

namespace {

class Logger : public nvinfer1::ILogger {
public:
    void log(Severity severity, const char *msg) noexcept override {
        if (severity <= Severity::kWARNING && msg) {
            fprintf(stderr, "[trt] %s\n", msg);
        }
    }
};

struct State {
    bool open;
    bool leaked;
    nvinfer1::IRuntime *runtime;
    nvinfer1::ICudaEngine *engine;
    nvinfer1::IExecutionContext *context;
    cudaStream_t stream;
    void *d_images;
    void *d_boxes;
    void *d_scores;
    void *d_labels;
    std::vector<float> h_images;
    std::vector<float> h_boxes;
    std::vector<float> h_scores;
    std::vector<int32_t> h_labels;
    uint32_t net_h;
    uint32_t net_w;
    uint32_t n_out;
    uint32_t l_out;
    int deadline_ms;
#if NV_TENSORRT_MAJOR < 10
    int images_index;
    int boxes_index;
    int scores_index;
    int labels_index;
    int nb_bindings;
#endif

    State()
        : open(false),
          leaked(false),
          runtime(0),
          engine(0),
          context(0),
          stream(0),
          d_images(0),
          d_boxes(0),
          d_scores(0),
          d_labels(0),
          net_h(0),
          net_w(0),
          n_out(0),
          l_out(0),
          deadline_ms(500)
#if NV_TENSORRT_MAJOR < 10
          ,
          images_index(-1),
          boxes_index(-1),
          scores_index(-1),
          labels_index(-1),
          nb_bindings(0)
#endif
    {
    }
};

Logger g_logger;
State g;

void set_err(char *err, size_t err_len, const char *msg) {
    if (!err || err_len == 0) {
        return;
    }
    snprintf(err, err_len, "%s", msg ? msg : "");
}

int deadline_ms() {
    const char *text = getenv("PRESENCE_TRT_DEADLINE_MS");
    if (!text || !*text) {
        return 500;
    }
    char *end = 0;
    long value = strtol(text, &end, 10);
    if (end == text || *end != '\0' || value <= 0 || value > 600000) {
        return 500;
    }
    return (int)value;
}

bool mul_size(size_t a, size_t b, size_t *out) {
    if (a != 0 && b > SIZE_MAX / a) {
        return false;
    }
    *out = a * b;
    return true;
}

void forget_device() {
    g.runtime = 0;
    g.engine = 0;
    g.context = 0;
    g.stream = 0;
    g.d_images = 0;
    g.d_boxes = 0;
    g.d_scores = 0;
    g.d_labels = 0;
    g.net_h = 0;
    g.net_w = 0;
    g.n_out = 0;
    g.l_out = 0;
    g.open = false;
}

void destroy_idle() {
    delete g.context;
    g.context = 0;
    delete g.engine;
    g.engine = 0;
    delete g.runtime;
    g.runtime = 0;
    if (g.d_images) {
        cudaFree(g.d_images);
    }
    if (g.d_boxes) {
        cudaFree(g.d_boxes);
    }
    if (g.d_scores) {
        cudaFree(g.d_scores);
    }
    if (g.d_labels) {
        cudaFree(g.d_labels);
    }
    if (g.stream) {
        cudaStreamDestroy(g.stream);
    }
    g.h_images.clear();
    g.h_boxes.clear();
    g.h_scores.clear();
    g.h_labels.clear();
    forget_device();
}

bool read_file(const char *path, std::vector<char> *out, char *err, size_t err_len) {
    std::ifstream in(path, std::ios::binary);
    if (!in) {
        set_err(err, err_len, "deserialize failed");
        return false;
    }
    in.seekg(0, std::ios::end);
    std::streamoff n = in.tellg();
    if (n <= 0) {
        set_err(err, err_len, "deserialize failed");
        return false;
    }
    in.seekg(0, std::ios::beg);
    out->resize((size_t)n);
    in.read(out->data(), n);
    if (!in) {
        set_err(err, err_len, "deserialize failed");
        return false;
    }
    return true;
}

bool images_dims(const nvinfer1::Dims &dims, uint32_t *h, uint32_t *w, char *err, size_t err_len) {
    if (dims.nbDims != 4 || dims.d[0] != 1 || dims.d[1] != 3 || dims.d[2] <= 0 || dims.d[3] <= 0) {
        set_err(err, err_len, "images is not 1x3xHxW");
        return false;
    }
    if (dims.d[2] > 8192 || dims.d[3] > 8192) {
        set_err(err, err_len, "images is not 1x3xHxW");
        return false;
    }
    *h = (uint32_t)dims.d[2];
    *w = (uint32_t)dims.d[3];
    return true;
}

bool output_dims(const nvinfer1::Dims &boxes, const nvinfer1::Dims &scores, const nvinfer1::Dims &labels,
                 uint32_t *n, uint32_t *l, char *err, size_t err_len) {
    if (boxes.nbDims != 2 || boxes.d[1] != 4 || boxes.d[0] <= 0) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    int count = boxes.d[0];
    bool scores_ok = (scores.nbDims == 1 && scores.d[0] == count) ||
                     (scores.nbDims == 2 && scores.d[0] == count && scores.d[1] == 1);
    if (!scores_ok || labels.nbDims != 2 || labels.d[0] != count || labels.d[1] <= 0) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    if (count > 4096 || labels.d[1] > 256) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    *n = (uint32_t)count;
    *l = (uint32_t)labels.d[1];
    return true;
}

#if NV_TENSORRT_MAJOR >= 10

const char *const kImages = "images";
const char *const kBoxes = "boxes";
const char *const kScores = "scores";
const char *const kLabels = "label_ids";

bool named(const char *want) {
    int count = g.engine->getNbIOTensors();
    for (int i = 0; i < count; i++) {
        const char *got = g.engine->getIOTensorName(i);
        if (got && std::strcmp(got, want) == 0) {
            return true;
        }
    }
    return false;
}

bool bind_engine(char *err, size_t err_len) {
    if (!named(kImages) || !named(kBoxes) || !named(kScores) || !named(kLabels)) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    nvinfer1::Dims images = g.engine->getTensorShape(kImages);
    nvinfer1::Dims boxes = g.engine->getTensorShape(kBoxes);
    nvinfer1::Dims scores = g.engine->getTensorShape(kScores);
    nvinfer1::Dims labels = g.engine->getTensorShape(kLabels);
    if (images.nbDims < 0 || boxes.nbDims < 0 || scores.nbDims < 0 || labels.nbDims < 0) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    if (g.engine->getTensorDataType(kImages) != nvinfer1::DataType::kFLOAT ||
        g.engine->getTensorDataType(kBoxes) != nvinfer1::DataType::kFLOAT ||
        g.engine->getTensorDataType(kScores) != nvinfer1::DataType::kFLOAT ||
        g.engine->getTensorDataType(kLabels) != nvinfer1::DataType::kINT32) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    if (!images_dims(images, &g.net_h, &g.net_w, err, err_len)) {
        return false;
    }
    return output_dims(boxes, scores, labels, &g.n_out, &g.l_out, err, err_len);
}

bool enqueue() {
    if (!g.context->setTensorAddress(kImages, g.d_images) ||
        !g.context->setTensorAddress(kBoxes, g.d_boxes) ||
        !g.context->setTensorAddress(kScores, g.d_scores) ||
        !g.context->setTensorAddress(kLabels, g.d_labels)) {
        return false;
    }
    return g.context->enqueueV3(g.stream);
}

#else

int binding_index(const char *name) {
    return g.engine->getBindingIndex(name);
}

bool bind_engine(char *err, size_t err_len) {
    g.images_index = binding_index("images");
    g.boxes_index = binding_index("boxes");
    g.scores_index = binding_index("scores");
    g.labels_index = binding_index("label_ids");
    g.nb_bindings = g.engine->getNbBindings();
    if (g.images_index < 0 || g.boxes_index < 0 || g.scores_index < 0 || g.labels_index < 0) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    if (g.engine->getBindingDataType(g.images_index) != nvinfer1::DataType::kFLOAT ||
        g.engine->getBindingDataType(g.boxes_index) != nvinfer1::DataType::kFLOAT ||
        g.engine->getBindingDataType(g.scores_index) != nvinfer1::DataType::kFLOAT ||
        g.engine->getBindingDataType(g.labels_index) != nvinfer1::DataType::kINT32) {
        set_err(err, err_len, "missing binding");
        return false;
    }
    if (!images_dims(g.engine->getBindingDimensions(g.images_index), &g.net_h, &g.net_w, err, err_len)) {
        return false;
    }
    return output_dims(g.engine->getBindingDimensions(g.boxes_index),
                       g.engine->getBindingDimensions(g.scores_index),
                       g.engine->getBindingDimensions(g.labels_index),
                       &g.n_out, &g.l_out, err, err_len);
}

bool enqueue() {
    std::vector<void *> bindings((size_t)g.nb_bindings, 0);
    bindings[(size_t)g.images_index] = g.d_images;
    bindings[(size_t)g.boxes_index] = g.d_boxes;
    bindings[(size_t)g.scores_index] = g.d_scores;
    bindings[(size_t)g.labels_index] = g.d_labels;
    void *const *bound = bindings.data();
    return g.context->enqueueV2(bound, g.stream, nullptr);
}

#endif

bool alloc_bytes(void **dst, size_t bytes) {
    if (bytes == 0) {
        return false;
    }
    return cudaMalloc(dst, bytes) == cudaSuccess;
}

void pack_nchw(const uint8_t *rgba, uint32_t frame_w, uint32_t frame_h, float *dst) {
    uint32_t net_w = g.net_w;
    uint32_t net_h = g.net_h;
    size_t plane = (size_t)net_h * (size_t)net_w;
    for (uint32_t y = 0; y < net_h; y++) {
        uint32_t sy = (uint32_t)(((uint64_t)y * frame_h) / net_h);
        if (sy >= frame_h) {
            sy = frame_h - 1;
        }
        for (uint32_t x = 0; x < net_w; x++) {
            uint32_t sx = (uint32_t)(((uint64_t)x * frame_w) / net_w);
            if (sx >= frame_w) {
                sx = frame_w - 1;
            }
            const uint8_t *px = rgba + ((size_t)sy * frame_w + sx) * 4;
            size_t at = (size_t)y * net_w + x;
            dst[at] = px[0] / 255.f;
            dst[plane + at] = px[1] / 255.f;
            dst[plane * 2 + at] = px[2] / 255.f;
        }
    }
}

int wait_stream() {
    struct timespec start;
    clock_gettime(CLOCK_MONOTONIC, &start);
    for (;;) {
        cudaError_t query = cudaStreamQuery(g.stream);
        if (query == cudaSuccess) {
            return 0;
        }
        if (query != cudaErrorNotReady) {
            cudaGetLastError();
            return -1;
        }
        cudaGetLastError();
        struct timespec now;
        clock_gettime(CLOCK_MONOTONIC, &now);
        int64_t elapsed = (now.tv_sec - start.tv_sec) * 1000 + (now.tv_nsec - start.tv_nsec) / 1000000;
        if (elapsed >= g.deadline_ms) {
            return 1;
        }
        struct timespec pause;
        pause.tv_sec = 0;
        pause.tv_nsec = 1000000;
        nanosleep(&pause, 0);
    }
}

}  // namespace

extern "C" {

int trt_open(const char *engine, char *err, size_t err_len) {
    if (g.leaked) {
        set_err(err, err_len, "busy stream leaked");
        return -1;
    }
    if (g.open) {
        destroy_idle();
    }
    forget_device();
    if (!engine || !*engine) {
        set_err(err, err_len, "deserialize failed");
        return -1;
    }
    std::vector<char> bytes;
    if (!read_file(engine, &bytes, err, err_len)) {
        return -1;
    }
    g.runtime = nvinfer1::createInferRuntime(g_logger);
    if (!g.runtime) {
        set_err(err, err_len, "deserialize failed");
        return -1;
    }
    g.engine = g.runtime->deserializeCudaEngine(bytes.data(), bytes.size());
    if (!g.engine) {
        delete g.runtime;
        g.runtime = 0;
        set_err(err, err_len, "deserialize failed");
        return -1;
    }
    g.context = g.engine->createExecutionContext();
    if (!g.context) {
        delete g.engine;
        g.engine = 0;
        delete g.runtime;
        g.runtime = 0;
        set_err(err, err_len, "deserialize failed");
        return -1;
    }
    if (!bind_engine(err, err_len)) {
        delete g.context;
        g.context = 0;
        delete g.engine;
        g.engine = 0;
        delete g.runtime;
        g.runtime = 0;
        return -1;
    }
    int least = 0;
    int greatest = 0;
    if (cudaDeviceGetStreamPriorityRange(&least, &greatest) != cudaSuccess) {
        delete g.context;
        g.context = 0;
        delete g.engine;
        g.engine = 0;
        delete g.runtime;
        g.runtime = 0;
        set_err(err, err_len, "cuda priority");
        return -1;
    }
    (void)greatest;
    // `least` is the less urgent end. The numerically smaller value is the urgent one.
    if (cudaStreamCreateWithPriority(&g.stream, cudaStreamNonBlocking, least) != cudaSuccess) {
        delete g.context;
        g.context = 0;
        delete g.engine;
        g.engine = 0;
        delete g.runtime;
        g.runtime = 0;
        set_err(err, err_len, "cuda priority");
        return -1;
    }
    size_t in_floats = 0;
    size_t box_floats = 0;
    size_t label_ints = 0;
    if (!mul_size((size_t)g.net_h, (size_t)g.net_w, &in_floats) || !mul_size(in_floats, 3, &in_floats) ||
        !mul_size((size_t)g.n_out, 4, &box_floats) || !mul_size((size_t)g.n_out, (size_t)g.l_out, &label_ints)) {
        destroy_idle();
        set_err(err, err_len, "images is not 1x3xHxW");
        return -1;
    }
    g.h_images.resize(in_floats);
    g.h_boxes.resize(box_floats);
    g.h_scores.resize(g.n_out);
    g.h_labels.resize(label_ints);
    if (!alloc_bytes(&g.d_images, in_floats * sizeof(float)) ||
        !alloc_bytes(&g.d_boxes, box_floats * sizeof(float)) ||
        !alloc_bytes(&g.d_scores, (size_t)g.n_out * sizeof(float)) ||
        !alloc_bytes(&g.d_labels, label_ints * sizeof(int32_t))) {
        destroy_idle();
        set_err(err, err_len, "cuda priority");
        return -1;
    }
    g.deadline_ms = deadline_ms();
    g.open = true;
    if (err && err_len) {
        err[0] = 0;
    }
    return 0;
}

int trt_input_size(uint32_t *h, uint32_t *w) {
    if (!g.open || !h || !w || g.net_h == 0 || g.net_w == 0) {
        return -1;
    }
    *h = g.net_h;
    *w = g.net_w;
    return 0;
}

int trt_infer(const uint8_t *rgba, uint32_t frame_w, uint32_t frame_h, float *boxes, float *scores,
              int32_t *label_ids, uint32_t max_n, uint32_t max_l, uint32_t *n, uint32_t *l) {
    if (!g.open || g.leaked || !rgba || !boxes || !scores || !label_ids || !n || !l) {
        return -1;
    }
    if (frame_w == 0 || frame_h == 0 || max_n == 0 || max_l == 0) {
        return -1;
    }
    pack_nchw(rgba, frame_w, frame_h, g.h_images.data());
    if (cudaMemcpyAsync(g.d_images, g.h_images.data(), g.h_images.size() * sizeof(float),
                        cudaMemcpyHostToDevice, g.stream) != cudaSuccess) {
        return -1;
    }
    if (!enqueue()) {
        return -1;
    }
    int waited = wait_stream();
    if (waited != 0) {
        return waited;
    }
    if (cudaMemcpyAsync(g.h_boxes.data(), g.d_boxes, g.h_boxes.size() * sizeof(float), cudaMemcpyDeviceToHost,
                        g.stream) != cudaSuccess ||
        cudaMemcpyAsync(g.h_scores.data(), g.d_scores, g.h_scores.size() * sizeof(float), cudaMemcpyDeviceToHost,
                        g.stream) != cudaSuccess ||
        cudaMemcpyAsync(g.h_labels.data(), g.d_labels, g.h_labels.size() * sizeof(int32_t),
                        cudaMemcpyDeviceToHost, g.stream) != cudaSuccess) {
        return -1;
    }
    if (cudaStreamSynchronize(g.stream) != cudaSuccess) {
        return -1;
    }
    uint32_t n_copy = g.n_out < max_n ? g.n_out : max_n;
    uint32_t l_copy = g.l_out < max_l ? g.l_out : max_l;
    for (uint32_t i = 0; i < n_copy; i++) {
        boxes[i * 4 + 0] = g.h_boxes[(size_t)i * 4 + 0];
        boxes[i * 4 + 1] = g.h_boxes[(size_t)i * 4 + 1];
        boxes[i * 4 + 2] = g.h_boxes[(size_t)i * 4 + 2];
        boxes[i * 4 + 3] = g.h_boxes[(size_t)i * 4 + 3];
        scores[i] = g.h_scores[i];
        for (uint32_t c = 0; c < l_copy; c++) {
            label_ids[(size_t)i * max_l + c] = g.h_labels[(size_t)i * g.l_out + c];
        }
    }
    *n = n_copy;
    *l = l_copy;
    return 0;
}

void trt_close(void) {
    if (g.leaked || !g.open) {
        return;
    }
    if (g.stream && cudaStreamQuery(g.stream) != cudaSuccess) {
        cudaGetLastError();
        fprintf(stderr, "[trt] close left a busy stream\n");
        g.open = false;
        g.leaked = true;
        return;
    }
    destroy_idle();
}

}  // extern "C"
