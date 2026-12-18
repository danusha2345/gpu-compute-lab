#include <cuda_runtime.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

int main(void) {
    int cnt = 0;
    if (cudaGetDeviceCount(&cnt) != cudaSuccess || cnt < 1) {
        fprintf(stderr, "NO_DEVICES cnt=%d\n", cnt);
        return 1;
    }
    printf("GCL_DEVS=%d\n", cnt); fflush(stdout);

    /* 1. Test cudaMemset + cudaEvent timing on dev 0 */
    if (cudaSetDevice(0) != cudaSuccess) return 2;
    const size_t sz = 128ULL * 1024ULL * 1024ULL;
    uint8_t *d0 = NULL, *h = (uint8_t *)malloc(sz);
    if (!h || cudaMalloc(&d0, sz) != cudaSuccess) return 3;

    cudaEvent_t ev0, ev1;
    if (cudaEventCreate(&ev0) != cudaSuccess || cudaEventCreate(&ev1) != cudaSuccess) return 4;
    cudaEventRecord(ev0, 0);
    if (cudaMemset(d0, 0x5a, sz) != cudaSuccess) return 5;
    cudaEventRecord(ev1, 0);
    float memset_ms = 0.0f;
    cudaEventElapsedTime(&memset_ms, ev0, ev1);

    if (cudaMemcpy(h, d0, sz, cudaMemcpyDeviceToHost) != cudaSuccess) return 6;
    for (size_t i = 0; i < sz; i++) {
        if (h[i] != 0x5a) {
            fprintf(stderr, "MEMSET_ERR off=%zu got=0x%02x\n", i, h[i]);
            return 7;
        }
    }
    printf("MEMSET_OK bytes=%zu ms=%.3f bw=%.1f_GB/s\n", sz, memset_ms,
           memset_ms > 0.0f ? ((double)sz / (1024.0 * 1024.0 * 1024.0)) / (memset_ms / 1000.0) : 0.0);
    fflush(stdout);

    if (cnt < 2) {
        printf("WIN_P2P_SINGLE_GPU_ONLY\n");
        free(h); cudaFree(d0); cudaEventDestroy(ev0); cudaEventDestroy(ev1);
        return 0;
    }

    /* 2. Full dual-GPU P2P test: dev 0 -> dev 1 -> dev 0 */
    int can01 = 0, can10 = 0;
    if (cudaDeviceCanAccessPeer(&can01, 0, 1) != cudaSuccess ||
        cudaDeviceCanAccessPeer(&can10, 1, 0) != cudaSuccess ||
        !can01 || !can10) {
        fprintf(stderr, "P2P_CAN_FAIL can01=%d can10=%d\n", can01, can10);
        return 8;
    }
    cudaSetDevice(0); cudaDeviceEnablePeerAccess(1, 0);
    cudaSetDevice(1); cudaDeviceEnablePeerAccess(0, 0);

    uint8_t *d1 = NULL;
    if (cudaMalloc(&d1, sz) != cudaSuccess) return 9;
    cudaMemset(d1, 0, sz);

    for (size_t i = 0; i < sz; i++) h[i] = (uint8_t)((i * 131 + 17) & 0xff);
    cudaSetDevice(0);
    if (cudaMemcpy(d0, h, sz, cudaMemcpyHostToDevice) != cudaSuccess) return 10;

    cudaEventRecord(ev0, 0);
    if (cudaMemcpyPeer(d1, 1, d0, 0, sz) != cudaSuccess) return 11;
    cudaEventRecord(ev1, 0);
    float p2p_ms = 0.0f;
    cudaEventElapsedTime(&p2p_ms, ev0, ev1);

    for (size_t i = 0; i < sz; i++) h[i] = 0;
    cudaSetDevice(1);
    if (cudaMemcpy(h, d1, sz, cudaMemcpyDeviceToHost) != cudaSuccess) return 12;
    for (size_t i = 0; i < sz; i++) {
        uint8_t exp = (uint8_t)((i * 131 + 17) & 0xff);
        if (h[i] != exp) {
            fprintf(stderr, "P2P_ERR off=%zu got=0x%02x exp=0x%02x\n", i, h[i], exp);
            return 13;
        }
    }

    double p2p_gbps = p2p_ms > 0.0f ? ((double)sz / (1024.0 * 1024.0 * 1024.0)) / (p2p_ms / 1000.0) : 0.0;
    printf("WIN_P2P_PASS devs=%d bytes=%zu ms=%.3f bw=%.2f_GB/s memset_ms=%.3f err=0\n",
           cnt, sz, p2p_ms, p2p_gbps, memset_ms);

    cudaSetDevice(1); cudaFree(d1);
    cudaSetDevice(0); cudaFree(d0);
    cudaEventDestroy(ev0); cudaEventDestroy(ev1);
    free(h);
    return 0;
}
