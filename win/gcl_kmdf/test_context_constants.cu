/* nvcc -arch=sm_86 -cubin test_context_constants.cu -o constants.cubin */
extern "C" {
__device__ unsigned lookup[1024];
__global__ void read_lookup(unsigned *out){
    unsigned i=blockDim.x*blockIdx.x+threadIdx.x;
    out[i]=lookup[i]^0xabcdef01u;
}
}
