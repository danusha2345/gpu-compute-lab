/* Build this file as C with the CUDA driver import library, and as
 * CUDA with nvcc -x cu -arch=sm_86 -cubin to produce the companion kernel. */
#ifdef __CUDACC__
extern "C" __global__ void graph_add(unsigned *dst, unsigned inc) {
    dst[threadIdx.x] += inc;
}
extern "C" __global__ void sibling(unsigned *dst, unsigned inc) {
    dst[threadIdx.x] += 3*inc;
}
#else
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <cuda.h>
#define OK(op) do {CUresult rc_=(op);if(rc_){fprintf(stderr,"FAIL line=%d rc=%d %s\n",__LINE__,(int)rc_,#op);return 1;}}while(0)
enum { N=8, ROUNDS=16, WORDS=32 };
int main(int argc,char **argv){
    if(argc!=3)return 2;
    LARGE_INTEGER hz,t0,t1;
    QueryPerformanceFrequency(&hz);
    OK(cuInit(0));
    for(int id=0;id<2;id++){
        CUdevice dev; CUcontext ctx; CUmodule mod; CUfunction fn;
        CUdeviceptr d; CUstream s;
        OK(cuDeviceGet(&dev,id));
        OK(cuDevicePrimaryCtxRetain(&ctx,dev));
        OK(cuCtxSetCurrent(ctx));
        OK(cuModuleLoad(&mod,argv[1]));
        OK(cuModuleGetFunction(&fn,mod,"graph_add"));
        OK(cuMemAlloc(&d,WORDS*sizeof(unsigned)));
        OK(cuStreamCreate(&s,CU_STREAM_NON_BLOCKING));
        CUgraph graph;
        CUgraphExec e;
        CUgraphNode nodes[N];
        CUDA_KERNEL_NODE_PARAMS p={0};
        unsigned inc=7,expected=0,data[WORDS]={0};
        void *args[]={&d,&inc};
        p.func=fn;p.kernelParams=args;
        p.gridDimX=p.gridDimY=p.gridDimZ=p.blockDimY=p.blockDimZ=1;
        p.blockDimX=WORDS;
        OK(cuGraphCreate(&graph,0));
        for(int j=0;j<N;j++)
            OK(cuGraphAddKernelNode(nodes+j,graph,j?nodes+j-1:NULL,j?1:0,&p));
        OK(cuGraphInstantiateWithFlags(&e,graph,0));
        OK(cuGraphDestroy(graph));
        OK(cuMemcpyHtoD(d,data,sizeof(data)));
        OK(cuCtxSynchronize());
        QueryPerformanceCounter(&t0);
        for(int r=0;r<=ROUNDS;r++){
            if(r){
                CUmodule temp;
                CUfunction other;
                OK(cuModuleLoad(&temp,argv[2]));
                OK(cuModuleGetFunction(&other,temp,"sibling"));
                inc=r;
                OK(cuLaunchKernel(other,1,1,1,WORDS,1,1,0,s,args,NULL));
                OK(cuStreamSynchronize(s));
                expected+=3*inc;
                OK(cuModuleUnload(temp));
            }
            OK(cuGraphLaunch(e,s));
            OK(cuStreamSynchronize(s));
            expected+=7*N;
            OK(cuMemcpyDtoH(data,d,sizeof(data)));
            for(int w=0;w<WORDS;w++)if(data[w]!=expected){
                fprintf(stderr,"MISMATCH gpu=%d round=%d w=%d got=%u expected=%u\n",id,r,w,data[w],expected);
                return 3;
            }
        }
        QueryPerformanceCounter(&t1);
        printf("PASS gpu=%d unload=%d graph=%d sum=%u elapsed_ms=%.3f\n",id,ROUNDS,ROUNDS+1,expected,(t1.QuadPart-t0.QuadPart)*1e3/hz.QuadPart);
        fflush(stdout);
        OK(cuGraphExecDestroy(e));
        OK(cuStreamDestroy(s));
        OK(cuMemFree(d));
        OK(cuModuleUnload(mod));
    }
    return 0;
}
#endif


