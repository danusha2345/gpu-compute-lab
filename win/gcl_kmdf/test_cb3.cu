extern "C" {
__constant__ unsigned bias = 41;
__constant__ unsigned weights[256] = {13};
__global__ void read_const(unsigned *out) {
    unsigned i=threadIdx.x;
    out[i]=weights[i]+bias;
}
}
