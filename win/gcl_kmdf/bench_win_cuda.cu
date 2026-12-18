#include <cuda_runtime.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

static double now_ms(void) {
    static LARGE_INTEGER freq;
    LARGE_INTEGER cnt;
    if (!freq.QuadPart) QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&cnt);
    return (double)cnt.QuadPart * 1000.0 / (double)freq.QuadPart;
}

__global__ void saxpy_k(const float *x, float *y, float a, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = a * x[i] + y[i];
}

__global__ void reduce_sum_k(const float *in, float *out, int n) {
    __shared__ float sdata[256];
    int tid = threadIdx.x;
    int i = blockIdx.x * blockDim.x + tid;
    sdata[tid] = (i < n) ? in[i] : 0.0f;
    __syncthreads();
    for (int s = blockDim.x / 2; s > 0; s >>= 1) {
        if (tid < s) sdata[tid] += sdata[tid + s];
        __syncthreads();
    }
    if (tid == 0) out[blockIdx.x] = sdata[0];
}

__global__ void vec_scale_add_k(const float *a, float *b, float s, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) b[i] = b[i] + s * a[i];
}

int main(void) {
    int cnt = 0;
    if (cudaGetDeviceCount(&cnt) != cudaSuccess || cnt < 1) return 1;
    cudaDeviceProp prop;
    cudaGetDeviceProperties(&prop, 0);

    /* 1. 4 MiB H2D / D2H + SAXPY 1M */
    const int n1 = 1 << 20;
    size_t sz1 = (size_t)n1 * sizeof(float);
    float *d_x = NULL, *d_y = NULL, *h_x = (float *)malloc(sz1), *h_y = (float *)malloc(sz1);
    for (int i = 0; i < n1; ++i) { h_x[i] = 1.0f; h_y[i] = 2.0f; }
    cudaMalloc(&d_x, sz1); cudaMalloc(&d_y, sz1);
    cudaMemcpy(d_x, h_x, sz1, cudaMemcpyHostToDevice); cudaDeviceSynchronize();

    double t0 = now_ms();
    cudaMemcpy(d_x, h_x, sz1, cudaMemcpyHostToDevice);
    cudaDeviceSynchronize();
    double h2d4_gbps = ((double)sz1 / 1e9) / ((now_ms() - t0) / 1000.0);

    t0 = now_ms();
    cudaMemcpy(h_y, d_x, sz1, cudaMemcpyDeviceToHost);
    cudaDeviceSynchronize();
    double d2h4_gbps = ((double)sz1 / 1e9) / ((now_ms() - t0) / 1000.0);

    /* Warmup */
    saxpy_k<<<(n1 + 255) / 256, 256>>>(d_x, d_y, 2.0f, n1);
    cudaDeviceSynchronize();

    t0 = now_ms();
    saxpy_k<<<(n1 + 255) / 256, 256>>>(d_x, d_y, 2.0f, n1);
    cudaDeviceSynchronize();
    double saxpy1_us = (now_ms() - t0) * 1000.0;

    t0 = now_ms();
    for (int i = 0; i < 64; ++i) saxpy_k<<<(n1 + 255) / 256, 256>>>(d_x, d_y, 2.0f, n1);
    cudaDeviceSynchronize();
    double batch64_us = ((now_ms() - t0) * 1000.0) / 64.0;

    cudaFree(d_x); cudaFree(d_y);
    free(h_x); free(h_y);

    /* 2. 64 MiB H2D / D2H + 128 MiB kernel */
    const int n3 = 16 * 1024 * 1024;
    size_t sz3 = (size_t)n3 * sizeof(float);
    float *d_a = NULL, *d_b = NULL, *h_a = (float *)malloc(sz3), *h_b = (float *)malloc(sz3);
    for (int i = 0; i < n3; ++i) { h_a[i] = 1.5f; h_b[i] = 0.5f; }
    cudaMalloc(&d_a, sz3); cudaMalloc(&d_b, sz3);

    t0 = now_ms();
    cudaMemcpy(d_a, h_a, sz3, cudaMemcpyHostToDevice);
    cudaDeviceSynchronize();
    double h2d64_gbps = ((double)sz3 / 1e9) / ((now_ms() - t0) / 1000.0);

    t0 = now_ms();
    cudaMemcpy(h_b, d_a, sz3, cudaMemcpyDeviceToHost);
    cudaDeviceSynchronize();
    double d2h64_gbps = ((double)sz3 / 1e9) / ((now_ms() - t0) / 1000.0);

    vec_scale_add_k<<<(n3 + 511) / 512, 512>>>(d_a, d_b, 3.0f, n3);
    cudaDeviceSynchronize();
    t0 = now_ms();
    vec_scale_add_k<<<(n3 + 511) / 512, 512>>>(d_a, d_b, 3.0f, n3);
    cudaDeviceSynchronize();
    double vec64_ms = now_ms() - t0;
    double vec64_gbps = ((double)sz3 * 3.0 / 1e9) / (vec64_ms / 1000.0);

    cudaFree(d_a); cudaFree(d_b);
    free(h_a); free(h_b);

    printf("BENCH dev='%s' h2d4=%.2f_GB/s d2h4=%.2f_GB/s h2d64=%.2f_GB/s d2h64=%.2f_GB/s saxpy1=%.1f_us batch64=%.2f_us/k vec64=%.2f_ms vec64_bw=%.1f_GB/s\n",
           prop.name, h2d4_gbps, d2h4_gbps, h2d64_gbps, d2h64_gbps,
           saxpy1_us, batch64_us, vec64_ms, vec64_gbps);
    return 0;
}
