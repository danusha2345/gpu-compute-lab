extern "C" __global__ void portable_transform(unsigned *p, unsigned mask) {
    unsigned i=threadIdx.x+blockDim.x*blockIdx.x;
    p[i] ^= mask + i*13u;
}
