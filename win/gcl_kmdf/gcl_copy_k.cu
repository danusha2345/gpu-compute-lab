#include <stdint.h>
__global__ void gcl_copy_u4_k(const uint4 *src, uint4 *dst, unsigned int n) {
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int stride = gridDim.x * blockDim.x;
    for (unsigned int i = idx; i < n; i += stride) {
        dst[i] = src[i];
    }
}
