// MSVC x64, CUDA 13: cl /EHsc /O2 /I"%CUDA_PATH%\include" stream_ids.cpp /link /LIBPATH:"%CUDA_PATH%\lib\x64" cuda.lib
#include <cuda.h>
#include <cstdio>
#include <set>
#include <thread>
#include <array>
#include <cstdlib>

#define OK(test) do { if (!(test)) { std::fprintf(stderr,"FAIL line %d: %s\n",__LINE__,#test); std::exit(1); } } while(0)
using Id = unsigned long long;
static Id stream_id(CUstream stream) {
    Id a = 0, b = 0;
    OK(cuStreamGetId(stream, &a) == CUDA_SUCCESS);
    OK(cuStreamGetId(stream, &b) == CUDA_SUCCESS);
    OK(a && a == b);
    return a;
}
int main() {
    int count = 0;
    OK(cuInit(0) == CUDA_SUCCESS);
    OK(cuDeviceGetCount(&count) == CUDA_SUCCESS && count > 0);
    std::set<Id> ids;
    for (int i = 0; i < count; ++i) {
        CUdevice dev;
        CUcontext ctx;
        OK(cuDeviceGet(&dev, i) == CUDA_SUCCESS);
        OK(cuDevicePrimaryCtxRetain(&ctx, dev) == CUDA_SUCCESS);
        OK(cuCtxSetCurrent(ctx) == CUDA_SUCCESS);
        Id legacy = stream_id(nullptr);
        OK(stream_id(CU_STREAM_LEGACY) == legacy);
        OK(ids.insert(legacy).second);
        OK(ids.insert(stream_id(CU_STREAM_PER_THREAD)).second);
        CUstream shared;
        OK(cuStreamCreate(&shared, CU_STREAM_NON_BLOCKING) == CUDA_SUCCESS);
        Id common = stream_id(shared);
        OK(ids.insert(common).second);
        std::array<std::thread,4> workers;
        Id per_thread[4] = {};
        for (int j = 0; j < 4; ++j) {
            workers[j] = std::thread([&,j] {
                OK(cuCtxSetCurrent(ctx) == CUDA_SUCCESS);
                OK(stream_id(nullptr) == legacy);
                OK(stream_id(shared) == common);
                per_thread[j] = stream_id(CU_STREAM_PER_THREAD);
                OK(cuCtxSetCurrent(nullptr) == CUDA_SUCCESS);
            });
        }
        for (auto& worker: workers) worker.join();
        for (auto value: per_thread) OK(ids.insert(value).second);
        OK(cuStreamDestroy(shared) == CUDA_SUCCESS);
        for (int j = 0; j < 64; ++j) {
            CUstream s;
            OK(cuStreamCreate(&s, 0) == CUDA_SUCCESS);
            OK(ids.insert(stream_id(s)).second);
            OK(cuStreamDestroy(s) == CUDA_SUCCESS);
        }
        OK(cuCtxSetCurrent(nullptr) == CUDA_SUCCESS);
        OK(cuDevicePrimaryCtxRelease(dev) == CUDA_SUCCESS);
        std::printf("PASS gpu=%d distinct_ids=%zu\n",i,ids.size());
    }
    return 0;
}
