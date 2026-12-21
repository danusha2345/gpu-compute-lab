/* Build against nvcuda.lib and the CUDA SDK. Use the same binary for
 * both drivers. Place the native benchmark outside the GCL DLL directory.
 * Each timed transfer has a different input and full readback verification. */
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <cuda.h>
#define CHECK(x) do { CUresult status_ = (x); if (status_ != CUDA_SUCCESS) { \
    fprintf(stderr, "line=%d rc=%d %s\n", __LINE__, (int)status_, #x); return 1; } } while(0)
static int compare_times(const void *p, const void *q) {
    double a = *(const double *)p, b = *(const double *)q;
    return (a > b) - (a < b);
}
int main(int argc, char **argv) {
    int sweep = argc == 2 && !strcmp(argv[1], "--sweep");
    int edges = argc == 2 && !strcmp(argv[1], "--edges");
    if (argc != 1 && !sweep && !edges) return 2;
    const size_t chunk=1ULL<<20;
    const size_t odd[]={1792*1024-1,1792*1024,1792*1024+1,2*chunk+4097,2*chunk+chunk/2,3*chunk-1,3*chunk+1,4*chunk+4097};
    const size_t cap = 64ULL << 20;
    const size_t sizes[] = {2*chunk,3*chunk,4*chunk,6*chunk,12*chunk,12*chunk+16,24*chunk,24*chunk+16};
    CUcontext ctx[2];
    CUdeviceptr buf[2];
    CUdevice gpu[2];
    LARGE_INTEGER freq, t0, t1;
    QueryPerformanceFrequency(&freq);
    uint8_t *input = malloc(cap+16), *output = malloc(cap+16);
    if (!input || !output) return 2;
    CHECK(cuInit(0));
    for (int i = 0; i < 2; ++i) {
        CHECK(cuDeviceGet(&gpu[i], i));
        CHECK(cuDevicePrimaryCtxRetain(&ctx[i], gpu[i]));
        CHECK(cuCtxSetCurrent(ctx[i]));
        CHECK(cuMemAlloc(&buf[i], cap + 16));
    }
    for (int src = 0; src < 2; ++src) {
        int dst = 1 - src, can = 0;
        CHECK(cuCtxSetCurrent(ctx[src]));
        CHECK(cuDeviceCanAccessPeer(&can, gpu[src], gpu[dst]));
        CUresult enabled = can ? cuCtxEnablePeerAccess(ctx[dst], 0) : CUDA_ERROR_NOT_SUPPORTED;
        printf("src=%d dst=%d can=%d enable_rc=%d\n",src,dst,can,(int)enabled);
    }
    for (int src = 0; src < 2; ++src) {
        int dst = 1 - src;
        for (int k = 0; k < ((sweep || edges) ? 8 : 4); ++k) {
            double elapsed[5];
            const size_t n = edges ? odd[k] : sizes[k];
            CUdeviceptr from = buf[src] + (k == 0 || k == 5 ? 1 : 0), to = buf[dst] + (k == 0 || k == 5 ? 3 : 0);
            if (edges) {
                from=buf[src]+((k==1 || k==2 || k==4) ? 0 : 1);
                to=buf[dst]+((k==1 || k==2 || k==4) ? 0 : 3);
            }
            size_t prefix = (size_t)(to-buf[dst]);
            size_t total = edges ? ((n+prefix+16)&~(size_t)15) : n;
            if (total>cap+16 || from-buf[src]+n>cap+16) return 5;
            for (int run = -1; run < 5; ++run) {
                for (size_t j = 0; j < n; ++j)
                    input[j] = (uint8_t)((j * 73U) ^ (j >> 8) ^ (j >> 17) ^ ((run + 1) * 47U) ^ src);
                if (edges) {
                    memset(output,0xa5,total);
                    CHECK(cuCtxSetCurrent(ctx[dst]));
                    CHECK(cuMemcpyHtoD(buf[dst],output,total));
                    CHECK(cuCtxSynchronize());
                }
                CHECK(cuCtxSetCurrent(ctx[src]));
                CHECK(cuMemcpyHtoD(from, input, n));
                CHECK(cuCtxSynchronize());
                QueryPerformanceCounter(&t0);
                CHECK(cuMemcpyPeer(to, ctx[dst], from, ctx[src], n));
                CHECK(cuCtxSynchronize());
                CHECK(cuCtxSetCurrent(ctx[dst]));
                CHECK(cuCtxSynchronize());
                QueryPerformanceCounter(&t1);
                if (run >= 0) elapsed[run] = (double)(t1.QuadPart-t0.QuadPart)/freq.QuadPart;
                if (edges) {
                    CHECK(cuMemcpyDtoH(output,buf[dst],total));
                    for (size_t j=0;j<prefix;++j) if(output[j]!=0xa5) return 6;
                    for (size_t j=prefix+n;j<total;++j) if(output[j]!=0xa5) return 7;
                    memmove(output,output+prefix,n);
                } else CHECK(cuMemcpyDtoH(output, to, n));
                if (memcmp(input, output, n)) {
                    size_t j = 0; while (j < n && input[j] == output[j]) ++j;
                    fprintf(stderr, "MISMATCH src=%d n=%zu run=%d offset=%zu\n",src,n,run,j);
                    return 3;
                }
            }
            qsort(elapsed, 5, sizeof(double), compare_times);
            printf("PASS %d->%d bytes=%zu median_us=%.2f GB/s=%.3f verified=6\n",
                   src,dst,n,elapsed[2]*1e6,n/elapsed[2]/1e9);
            fflush(stdout);
        }
    }
    for (int src = 0; src < 2; ++src) {
        int dst = 1 - src;
        if (sweep || edges) break; /* compare transfers alone, including drivers without capture */
        CUstream stream;
        CUgraph graph;
        CUgraphExec exec;
        size_t n = (5ULL << 20)+3;
        CHECK(cuCtxSetCurrent(ctx[src]));
        CHECK(cuStreamCreate(&stream, CU_STREAM_NON_BLOCKING));
        CHECK(cuStreamBeginCapture(stream, CU_STREAM_CAPTURE_MODE_THREAD_LOCAL));
        CHECK(cuMemcpyPeerAsync(buf[dst], ctx[dst], buf[src], ctx[src], n, stream));
        CHECK(cuStreamEndCapture(stream, &graph));
        CHECK(cuGraphInstantiate(&exec, graph, 0));
        CHECK(cuGraphDestroy(graph));
        for (int pass = 0; pass < 2; ++pass) {
            CHECK(cuCtxSetCurrent(ctx[src]));
            memset(input, 0x36 + pass + 2 * src, n);
            CHECK(cuMemcpyHtoD(buf[src], input, n));
            CHECK(cuCtxSynchronize());
            CHECK(cuGraphLaunch(exec, stream));
            CHECK(cuStreamSynchronize(stream));
            CHECK(cuCtxSetCurrent(ctx[dst]));
            CHECK(cuMemcpyDtoH(output, buf[dst], n));
            if (memcmp(input, output, n)) { fprintf(stderr, "GRAPH_MISMATCH %d->%d pass=%d\n",src,dst,pass); return 4; }
        }
        CHECK(cuCtxSetCurrent(ctx[src]));
        CHECK(cuGraphExecDestroy(exec));
        CHECK(cuStreamDestroy(stream));
        printf("GRAPH_PASS %d->%d replays=2\n",src,dst);
    }
    for (int i = 0; i < 2; ++i) {
        CHECK(cuCtxSetCurrent(ctx[i]));
        CHECK(cuMemFree(buf[i]));
    }
    free(input); free(output);
    return 0;
}


