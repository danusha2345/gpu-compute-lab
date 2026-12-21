// Deterministic FP16 inputs, FP32 accumulator, column-major T/N like Strata Hy4.
#include <windows.h>
#include <cuda_runtime_api.h>
#include <cublas_v2.h>
#include <cstdio>
#include <cstdlib>
#include <vector>
#include <cmath>
#include <chrono>
#include <algorithm>
#define CHECK(x) do {int r=(x);if(r){fprintf(stderr,"line %d %s rc=%d\n",__LINE__,#x,r);return 1;}}while(0)
using Clock=std::chrono::steady_clock;
int main(int argc,char **argv){
    if(argc!=3) return 2;
    const int gpu=atoi(argv[1]);
    CHECK(cudaSetDevice(gpu));
    char pci[80]={},path[MAX_PATH]={};
    CHECK(cudaDeviceGetPCIBusId(pci,sizeof pci,gpu));
    cudaStream_t stream;
    CHECK(cudaStreamCreateWithFlags(&stream,cudaStreamNonBlocking));
    cublasHandle_t h;
    CHECK(cublasCreate(&h));
    CHECK(cublasSetMathMode(h,CUBLAS_DEFAULT_MATH));
    CHECK(cublasSetStream(h,stream));
    void *scratch=nullptr;
    if(getenv("CX_TEST_WORKSPACE")){
        CHECK(cudaMalloc(&scratch,4194304));
        CHECK(cublasSetWorkspace(h,scratch,4194304));
    }
    if(auto module=GetModuleHandleA("E:\\gpu-compute-lab\\win\\gcl_kmdf\\nvcuda.dll")){
        GetModuleFileNameA(module,path,MAX_PATH);
        printf("GCL module %s\n",path);
    }
    for(auto name:{"nvcuda.dll","cublas64_13.dll","cublasLt64_13.dll"}){
        auto lib=GetModuleHandleA(name);
        if(!lib||!GetModuleFileNameA(lib,path,MAX_PATH)) return 3;
        printf("gpu=%d pci=%s %s\n",gpu,pci,path);
    }
    struct Shape {int m,n,k;};
    const Shape shapes[]={{16,16,16},{1024,128,3072},{8192,128,1024},{576,128,3072}};
    for(auto s:shapes){
        const int m=s.m,n=s.n,k=s.k;
        std::vector<unsigned short>a(k*m),b(k*n);
        std::vector<float>c(m*n),ref;
        unsigned seed=41;
        for(auto v:{&a,&b}) for(auto& x:*v){
            seed=1664525u*seed+1013904223u;
            x=(seed>>16&0x8000)|(0x2400+((seed>>8)%0x1800));
        }
        unsigned short *A,*B;
        float *C;
        CHECK(cudaMalloc((void**)&A,2*a.size()));
        CHECK(cudaMalloc((void**)&B,2*b.size()));
        CHECK(cudaMalloc((void**)&C,4*c.size()));
        CHECK(cudaMemcpy(A,a.data(),2*a.size(),cudaMemcpyHostToDevice));
        CHECK(cudaMemcpy(B,b.data(),2*b.size(),cudaMemcpyHostToDevice));
        CHECK(cudaDeviceSynchronize());
        float one=1,zero=0;
        std::vector<double> times;
        for(int i=0;i<8;i++){
            auto start=Clock::now();
            CHECK(cublasGemmEx(h,CUBLAS_OP_T,CUBLAS_OP_N,m,n,k,&one,A,CUDA_R_16F,k,B,CUDA_R_16F,k,&zero,C,CUDA_R_32F,m,CUBLAS_COMPUTE_32F,CUBLAS_GEMM_DEFAULT_TENSOR_OP));
            CHECK(cudaStreamSynchronize(stream));
            times.push_back(std::chrono::duration<double,std::micro>(Clock::now()-start).count());
            CHECK(cudaMemcpy(c.data(),C,4*c.size(),cudaMemcpyDeviceToHost));
            for(float x:c) if(!std::isfinite(x))return 5;
            if(!i)ref=c;
            if(memcmp(ref.data(),c.data(),4*c.size()))return 6;
        }
        std::sort(times.begin()+1,times.end());
        char file[512];
        snprintf(file,sizeof file,"%s_%d.bin",argv[2],m);
        FILE *f=fopen(file,"wb");
        if(!f||fwrite(c.data(),4,c.size(),f)!=c.size()||fclose(f))return 7;
        printf("m=%d n=%d k=%d repeats=8 median_us=%.2f first=%.9g\n",m,n,k,times[4],c[0]);
        fflush(stdout);
        CHECK(cudaFree(C));CHECK(cudaFree(B));CHECK(cudaFree(A));
    }
    CHECK(cublasDestroy(h));
    if(scratch)CHECK(cudaFree(scratch));
    CHECK(cudaStreamDestroy(stream));
    return 0;
}
