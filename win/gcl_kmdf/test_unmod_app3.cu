#include <cuda_runtime.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

__global__ void atomic_hist_k(const uint32_t *in, uint32_t *hist, int n) {
    extern __shared__ uint32_t sh[];
    int tid = threadIdx.x;
    if (tid < 256) sh[tid] = 0u;
    __syncthreads();
    int i = blockIdx.x * blockDim.x + tid;
    for (; i < n; i += blockDim.x * gridDim.x) {
        atomicAdd(&sh[in[i] & 255u], 1u);
    }
    __syncthreads();
    if (tid < 256 && sh[tid]) {
        atomicAdd(&hist[tid], sh[tid]);
    }
}

__global__ void scale_add_k(float *out, const float *a, float k, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) out[i] = a[i] * k + 1.0f;
}

int main(void) {
    if (cudaSetDevice(0) != cudaSuccess) { printf("APP3_FAIL setdev\n"); return 1; }
    const int N = 1 << 18; /* 262,144 elements */
    uint32_t *h_in = NULL, *d_in = NULL, *d_hist = NULL;
    float *h_a = NULL, *h_out = NULL, *d_a = NULL, *d_out = NULL;
    if (cudaHostAlloc(&h_in, (size_t)N * sizeof(uint32_t), 0) != cudaSuccess ||
        cudaHostAlloc(&h_a, (size_t)N * sizeof(float), 0) != cudaSuccess ||
        cudaHostAlloc(&h_out, (size_t)N * sizeof(float), 0) != cudaSuccess) {
        printf("APP3_FAIL hostalloc\n");
        return 2;
    }
    for (int i = 0; i < N; i++) {
        h_in[i] = (uint32_t)(i & 255);
        h_a[i] = (float)(i % 13);
    }
    cudaMalloc(&d_in, (size_t)N * sizeof(uint32_t));
    cudaMalloc(&d_hist, 256u * sizeof(uint32_t));
    cudaMalloc(&d_a, (size_t)N * sizeof(float));
    cudaMalloc(&d_out, (size_t)N * sizeof(float));
    cudaMemset(d_hist, 0, 256u * sizeof(uint32_t));

    cudaEvent_t ev0, ev1;
    cudaEventCreate(&ev0);
    cudaEventCreate(&ev1);
    cudaMemcpyAsync(d_in, h_in, (size_t)N * sizeof(uint32_t), cudaMemcpyHostToDevice, 0);
    cudaMemcpyAsync(d_a, h_a, (size_t)N * sizeof(float), cudaMemcpyHostToDevice, 0);
    cudaEventRecord(ev0, 0);
    atomic_hist_k<<<64, 256, 256u * sizeof(uint32_t)>>>(d_in, d_hist, N);
    scale_add_k<<<N / 256, 256>>>(d_out, d_a, 2.5f, N);
    cudaEventRecord(ev1, 0);
    cudaEventSynchronize(ev1);
    float ms = 0.0f;
    cudaEventElapsedTime(&ms, ev0, ev1);

    uint32_t h_hist[256] = { 0 };
    cudaMemcpy(h_hist, d_hist, sizeof(h_hist), cudaMemcpyDeviceToHost);
    cudaMemcpy(h_out, d_out, (size_t)N * sizeof(float), cudaMemcpyDeviceToHost);

    int hist_err = 0, out_err = 0;
    uint32_t exp_bin = (uint32_t)(N / 256);
    for (int i = 0; i < 256; i++) if (h_hist[i] != exp_bin) hist_err++;
    for (int i = 0; i < N; i++) {
        float want = (float)(i % 13) * 2.5f + 1.0f;
        if (h_out[i] != want) { out_err++; break; }
    }
    printf("APP3 hist_err=%d out_err=%d ms=%.3f\n", hist_err, out_err, ms);
    cudaEventDestroy(ev1);
    cudaEventDestroy(ev0);
    cudaFree(d_out); cudaFree(d_a); cudaFree(d_hist); cudaFree(d_in);
    cudaFreeHost(h_out); cudaFreeHost(h_a); cudaFreeHost(h_in);
    return (hist_err == 0 && out_err == 0) ? 0 : 3;
}
