#include <cuda_runtime.h>
#include <math.h>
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
    float *d_x = NULL, *d_y = NULL, *h_x = NULL, *h_y = NULL, *h_out = NULL;
    if (cudaMalloc(&d_x, sz) != cudaSuccess) return 3;
    if (cudaMalloc(&d_y, sz) != cudaSuccess) return 4;
    h_x = (float *)malloc(sz);
    h_y = (float *)malloc(sz);
    h_out = (float *)malloc(sz);
    if (!h_x || !h_y || !h_out) return 5;

    for (int i = 0; i < n; ++i) {
        h_x[i] = (float)(i % 97) * 0.25f;
        h_y[i] = (float)(i % 53) * 0.5f;
    }
    if (cudaMemcpy(d_x, h_x, sz, cudaMemcpyHostToDevice) != cudaSuccess) return 6;
    if (cudaMemcpy(d_y, h_y, sz, cudaMemcpyHostToDevice) != cudaSuccess) return 6;

    saxpy_k<<<(n + 255) / 256, 256>>>(d_x, d_y, 2.0f, n);
    if (cudaDeviceSynchronize() != cudaSuccess) return 6;
    if (cudaMemcpy(h_out, d_y, sz, cudaMemcpyDeviceToHost) != cudaSuccess) return 6;

    float max_err = 0.0f;
    for (int i = 0; i < n; ++i) {
        float exp = 2.0f * h_x[i] + h_y[i];
        float err = fabsf(h_out[i] - exp);
        if (err > max_err) max_err = err;
    }

    free(h_x);
    free(h_y);
    free(h_out);
    cudaFree(d_x);
    cudaFree(d_y);
    printf("WIN_NVCC_PASS dev='%s' sm=%d.%d n=%d max_err=%g\n",
           prop.name, prop.major, prop.minor, n, (double)max_err);
    return (max_err < 1e-5f) ? 0 : 7;
}
