#include <cuda_runtime.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

__global__ void reduce_sum_k(const float *in, float *out, int n) {
    __shared__ float sm[256];
    int tid = threadIdx.x;
    int i = blockIdx.x * blockDim.x + tid;
    float v = 0.0f;
    for (; i < n; i += blockDim.x * gridDim.x) v += in[i];
    sm[tid] = v;
    __syncthreads();
    for (int s = 128; s > 0; s >>= 1) {
        if (tid < s) sm[tid] += sm[tid + s];
        __syncthreads();
    }
    if (tid == 0) out[blockIdx.x] = sm[0];
}

__global__ void fill_pattern_k(uint32_t *out, uint32_t n, uint32_t seed) {
    uint32_t i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) out[i] = i * 2654435761u ^ seed;
}

int main(void) {
    if (cudaSetDevice(0) != cudaSuccess) {
        printf("APP2_FAIL setdev\n");
        return 1;
    }
    cudaDeviceProp prop;
    if (cudaGetDeviceProperties(&prop, 0) != cudaSuccess) {
        printf("APP2_FAIL getprop\n");
        return 1;
    }
    const int N = 1 << 20; /* 1M elements */
    const int BLOCKS = 256;
    float *h_in = (float *)malloc((size_t)N * sizeof(float));
    float *h_out = (float *)malloc((size_t)BLOCKS * sizeof(float));
    uint32_t *h_pat = (uint32_t *)malloc((size_t)N * sizeof(uint32_t));
    float *d_in = NULL, *d_out = NULL;
    uint32_t *d_pat = NULL;
    for (int i = 0; i < N; i++) h_in[i] = (float)(i % 7 + 1);

    if (cudaMalloc(&d_in, (size_t)N * sizeof(float)) != cudaSuccess ||
        cudaMalloc(&d_out, (size_t)BLOCKS * sizeof(float)) != cudaSuccess ||
        cudaMalloc(&d_pat, (size_t)N * sizeof(uint32_t)) != cudaSuccess) {
        printf("APP2_FAIL malloc\n");
        return 2;
    }
    cudaMemset(d_out, 0, (size_t)BLOCKS * sizeof(float));
    cudaMemcpy(d_in, h_in, (size_t)N * sizeof(float), cudaMemcpyHostToDevice);
    reduce_sum_k<<<BLOCKS, 256>>>(d_in, d_out, N);
    fill_pattern_k<<<N / 256, 256>>>(d_pat, (uint32_t)N, 0x12345678u);
    cudaDeviceSynchronize();

    cudaMemcpy(h_out, d_out, (size_t)BLOCKS * sizeof(float), cudaMemcpyDeviceToHost);
    cudaMemcpy(h_pat, d_pat, (size_t)N * sizeof(uint32_t), cudaMemcpyDeviceToHost);

    double sum = 0.0, expected = 0.0;
    for (int i = 0; i < BLOCKS; i++) sum += h_out[i];
    for (int i = 0; i < N; i++) expected += (double)(i % 7 + 1);
    int pat_err = 0;
    for (int i = 0; i < N; i++) {
        uint32_t want = (uint32_t)i * 2654435761u ^ 0x12345678u;
        if (h_pat[i] != want) pat_err++;
    }
    int sum_ok = (sum > expected - 1.0 && sum < expected + 1.0);
    printf("APP2 dev='%s' sum=%.0f exp=%.0f sum_ok=%d pat_err=%d\n",
           prop.name, sum, expected, sum_ok, pat_err);
    cudaFree(d_pat);
    cudaFree(d_out);
    cudaFree(d_in);
    free(h_pat);
    free(h_out);
    free(h_in);
    return (sum_ok && pat_err == 0) ? 0 : 3;
}
