#include <cuda_runtime.h>
#include <stdio.h>
#include <stdlib.h>

__global__ void saxpy_k(const float *x, float *y, float a, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = a * x[i] + y[i];
}

int main(void) {
    int cnt = 0;
    if (cudaGetDeviceCount(&cnt) != cudaSuccess || cnt < 1) return 1;
    cudaDeviceProp prop;
    if (cudaGetDeviceProperties(&prop, 0) != cudaSuccess) return 2;

    const int n = 1 << 20;
    size_t sz = (size_t)n * sizeof(float);
    float *d_x = NULL, *d_y = NULL, *h_pin = NULL;
    if (cudaMalloc(&d_x, sz) != cudaSuccess) return 3;
    if (cudaMalloc(&d_y, sz) != cudaSuccess) return 4;
    if (cudaMallocHost(&h_pin, 16ULL << 20) != cudaSuccess) return 5;

    cudaMemcpy(d_x, h_pin, sz, cudaMemcpyHostToDevice);
    for (int i = 0; i < 64; ++i) {
        saxpy_k<<<(n + 255) / 256, 256>>>(d_x, d_y, 2.0f, n);
    }
    if (cudaDeviceSynchronize() != cudaSuccess) return 6;

    cudaFreeHost(h_pin);
    cudaFree(d_x);
    cudaFree(d_y);
    printf("WIN_NVCC_PASS dev='%s' sm=%d.%d n=%d batch64_dispatched=1\n", prop.name, prop.major, prop.minor, n);
    return 0;
}
