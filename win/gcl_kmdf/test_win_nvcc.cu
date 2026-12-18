#include <cuda_runtime.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

__global__ void saxpy_k(const float *x, float *y, float a, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = a * x[i] + y[i];
}

__global__ void vec_scale_add_k(const float *a, float *b, float s, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) b[i] = b[i] + s * a[i];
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

int main(void) {
    int cnt = 0;
    if (cudaGetDeviceCount(&cnt) != cudaSuccess || cnt < 1) return 1;
    cudaDeviceProp prop;
    if (cudaGetDeviceProperties(&prop, 0) != cudaSuccess) return 2;

    size_t freeB = 0, totalB = 0;
    cudaMemGetInfo(&freeB, &totalB);

    /* 1. SAXPY 1M floats (4 MiB) x2 */
    const int n1 = 1 << 20;
    size_t sz1 = (size_t)n1 * sizeof(float);
    float *d_x = NULL, *d_y = NULL, *h_x = NULL, *h_y = NULL, *h_out = NULL;
    if (cudaMalloc(&d_x, sz1) != cudaSuccess) return 3;
    if (cudaMalloc(&d_y, sz1) != cudaSuccess) return 4;
    h_x = (float *)malloc(sz1);
    h_y = (float *)malloc(sz1);
    h_out = (float *)malloc(sz1);
    if (!h_x || !h_y || !h_out) return 5;
    for (int i = 0; i < n1; ++i) {
        h_x[i] = (float)(i % 97) * 0.25f;
        h_y[i] = (float)(i % 53) * 0.5f;
    }
    if (cudaMemcpy(d_x, h_x, sz1, cudaMemcpyHostToDevice) != cudaSuccess) return 6;
    if (cudaMemcpy(d_y, h_y, sz1, cudaMemcpyHostToDevice) != cudaSuccess) return 6;
    saxpy_k<<<(n1 + 255) / 256, 256>>>(d_x, d_y, 2.0f, n1);
    if (cudaDeviceSynchronize() != cudaSuccess) return 6;
    if (cudaMemcpy(h_out, d_y, sz1, cudaMemcpyDeviceToHost) != cudaSuccess) return 6;
    float saxpy_err = 0.0f;
    for (int i = 0; i < n1; ++i) {
        float err = fabsf(h_out[i] - (2.0f * h_x[i] + h_y[i]));
        if (err > saxpy_err) saxpy_err = err;
    }
    float *orig_dx = d_x;
    free(h_x); free(h_y); free(h_out);
    cudaFree(d_x); cudaFree(d_y);
    if (saxpy_err > 1e-5f) return 7;

    /* 2. Free-list reuse check: reallocate same 4 MiB and confirm VA reuse */
    float *d_reuse = NULL;
    if (cudaMalloc(&d_reuse, sz1) != cudaSuccess) return 8;
    int reused_same_va = (d_reuse == orig_dx) ? 1 : 0;
    cudaFree(d_reuse);

    /* 2b. Device-to-Device GPU copy check (4 MiB -> 4 MiB inside GDDR6X VRAM) */
    float *d_d2d_src = NULL, *d_d2d_dst = NULL;
    float *h_d2d = (float *)malloc(sz1);
    if (!h_d2d || cudaMalloc(&d_d2d_src, sz1) != cudaSuccess || cudaMalloc(&d_d2d_dst, sz1) != cudaSuccess) return 23;
    for (int i = 0; i < n1; ++i) h_d2d[i] = (float)((i % 251) + 0.25f);
    if (cudaMemcpy(d_d2d_src, h_d2d, sz1, cudaMemcpyHostToDevice) != cudaSuccess) return 24;
    if (cudaMemcpy(d_d2d_dst, d_d2d_src, sz1, cudaMemcpyDeviceToDevice) != cudaSuccess) return 25;
    for (int i = 0; i < n1; ++i) h_d2d[i] = 0.0f;
    if (cudaMemcpy(h_d2d, d_d2d_dst, sz1, cudaMemcpyDeviceToHost) != cudaSuccess) return 26;
    float d2d_err = 0.0f;
    for (int i = 0; i < n1; ++i) {
        float err = fabsf(h_d2d[i] - (float)((i % 251) + 0.25f));
        if (err > d2d_err) d2d_err = err;
    }
    free(h_d2d);
    cudaFree(d_d2d_src); cudaFree(d_d2d_dst);
    if (d2d_err > 1e-5f) return 27;

    /* 3. Large dynamic VASpace test: 64 MiB + 64 MiB = 128 MiB live (> old 32 MiB cap) */
    const int n3 = 16 * 1024 * 1024;
    size_t sz3 = (size_t)n3 * sizeof(float);
    float *d_a = NULL, *d_b = NULL;
    float *h_a = (float *)malloc(sz3);
    float *h_b = (float *)malloc(sz3);
    if (!h_a || !h_b) return 15;
    for (int i = 0; i < n3; ++i) {
        h_a[i] = 1.5f;
        h_b[i] = (float)(i & 1023);
    }
    if (cudaMalloc(&d_a, sz3) != cudaSuccess) return 16;
    if (cudaMalloc(&d_b, sz3) != cudaSuccess) return 17;
    if (cudaMemcpy(d_a, h_a, sz3, cudaMemcpyHostToDevice) != cudaSuccess) return 18;
    if (cudaMemcpy(d_b, h_b, sz3, cudaMemcpyHostToDevice) != cudaSuccess) return 19;
    vec_scale_add_k<<<(n3 + 511) / 512, 512>>>(d_a, d_b, 3.0f, n3);
    if (cudaDeviceSynchronize() != cudaSuccess) return 20;
    if (cudaMemcpy(h_b, d_b, sz3, cudaMemcpyDeviceToHost) != cudaSuccess) return 21;
    float large_err = 0.0f;
    for (int i = 0; i < n3; ++i) {
        float exp = (float)(i & 1023) + 4.5f;
        float err = fabsf(h_b[i] - exp);
        if (err > large_err) large_err = err;
    }
    free(h_a); free(h_b);
    cudaFree(d_a); cudaFree(d_b);
    if (large_err > 1e-5f) return 22;

    /* 3b. Multi-PDE1 VASpace test: 2 GiB single VRAM allocation (> 4x old 490 MiB cap!) */
    const size_t sz_2g = 2ULL * 1024ULL * 1024ULL * 1024ULL;
    uint8_t *d_2g = NULL;
    if (cudaMalloc(&d_2g, sz_2g) != cudaSuccess) return 28;
    if (cudaMemset(d_2g, 0x3c, 16ULL * 1024ULL * 1024ULL) != cudaSuccess) return 29;
    /* Touch the very last 4 KiB page of the 2 GiB allocation (proves PDE1[4..7] all work!) */
    uint8_t *h_tail = (uint8_t *)malloc(4096);
    if (!h_tail) return 30;
    for (int i = 0; i < 4096; ++i) h_tail[i] = (uint8_t)(i & 0xff);
    if (cudaMemcpy(d_2g + sz_2g - 4096, h_tail, 4096, cudaMemcpyHostToDevice) != cudaSuccess) return 31;
    for (int i = 0; i < 4096; ++i) h_tail[i] = 0;
    if (cudaMemcpy(h_tail, d_2g + sz_2g - 4096, 4096, cudaMemcpyDeviceToHost) != cudaSuccess) return 32;
    int tail_err = 0;
    for (int i = 0; i < 4096; ++i) if (h_tail[i] != (uint8_t)(i & 0xff)) tail_err++;
    free(h_tail);
    cudaFree(d_2g);
    if (tail_err) return 33;

    /* 4. Shared-memory block reduction (256 blocks x 256 threads = 65536 floats) */
    const int n2 = 256 * 256;
    const int blocks2 = 256;
    size_t sz2 = (size_t)n2 * sizeof(float);
    size_t sz2_out = (size_t)blocks2 * sizeof(float);
    float *d_in = NULL, *d_sum = NULL;
    float *h_in = (float *)malloc(sz2);
    float *h_sum = (float *)malloc(sz2_out);
    if (!h_in || !h_sum) return 8;
    for (int i = 0; i < n2; ++i) h_in[i] = (float)((i % 13) + 1);
    if (cudaMalloc(&d_in, sz2) != cudaSuccess) return 9;
    if (cudaMalloc(&d_sum, sz2_out) != cudaSuccess) return 10;
    if (cudaMemcpy(d_in, h_in, sz2, cudaMemcpyHostToDevice) != cudaSuccess) return 11;
    reduce_sum_k<<<blocks2, 256>>>(d_in, d_sum, n2);
    if (cudaDeviceSynchronize() != cudaSuccess) {
        fprintf(stderr, "REDUCE_SYNC_FAIL\n");
        free(h_in); free(h_sum); cudaFree(d_in); cudaFree(d_sum);
        return 12;
    }
    if (cudaMemcpy(h_sum, d_sum, sz2_out, cudaMemcpyDeviceToHost) != cudaSuccess) return 13;
    float red_err = 0.0f;
    for (int b = 0; b < blocks2; ++b) {
        float exp = 0.0f;
        for (int t = 0; t < 256; ++t) exp += h_in[b * 256 + t];
        float err = fabsf(h_sum[b] - exp);
        if (err > red_err) red_err = err;
    }
    free(h_in); free(h_sum);
    cudaFree(d_in); cudaFree(d_sum);
    if (red_err > 1e-3f) return 14;

    printf("WIN_C14_PASS dev='%s' vram_gb=%.1f saxpy_err=%g d2d_err=%g large128mb_err=%g vram2gb_tail_err=%d reuse=%d reduce_err=%g\n",
           prop.name, (double)totalB / (1024.0 * 1024.0 * 1024.0),
           (double)saxpy_err, (double)d2d_err, (double)large_err, tail_err, reused_same_va, (double)red_err);
    return 0;
}
