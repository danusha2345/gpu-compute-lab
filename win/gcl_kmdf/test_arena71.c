/* Build this file as C with the CUDA driver import library, and as
 * CUDA with nvcc -x cu -arch=sm_86 -cubin to produce the companion kernel. */
#ifdef __CUDACC__
extern "C" __global__ void graph_add(unsigned *dst, unsigned inc) {
    dst[threadIdx.x] += inc;
}
#else
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <cuda.h>
#define OK(op) do {CUresult rc_=(op);if(rc_){fprintf(stderr,"FAIL line=%d rc=%d %s\n",__LINE__,(int)rc_,#op);return 1;}}while(0)
enum { N=32, LIVE=1024, ROUNDS=12, TYPES=17, WORDS=32 };
int main(int argc,char **argv){
    if(argc!=2)return 2;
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
        CUgraph graphs[TYPES];
        CUgraphExec e[LIVE]={0};
        unsigned tag[LIVE]={0};
        for(int k=0;k<TYPES;k++){
            CUgraphNode nodes[N];
            CUDA_KERNEL_NODE_PARAMS p={0};
            unsigned inc=k+1;
            void *args[]={&d,&inc};
            p.func=fn;p.kernelParams=args;
            p.gridDimX=p.gridDimY=p.gridDimZ=p.blockDimY=p.blockDimZ=1;
            p.blockDimX=WORDS;
            OK(cuGraphCreate(&graphs[k],0));
            for(int j=0;j<N;j++)
                OK(cuGraphAddKernelNode(nodes+j,graphs[k],j?nodes+j-1:NULL,j?1:0,&p));
        }
        QueryPerformanceCounter(&t0);
        for(int round=0;round<=ROUNDS;round++){
            /* Keep even handles live across all replacements. */
            if(round)for(int j=1;j<LIVE;j+=2)OK(cuGraphExecDestroy(e[j]));
            for(int j=round?1:0;j<LIVE;j+=round?2:1){
                tag[j]=(j+round*7)%TYPES;
                OK(cuGraphInstantiateWithFlags(&e[j],graphs[tag[j]],0));
            }
            unsigned data[WORDS]={0},expected=0;
            OK(cuMemcpyHtoD(d,data,sizeof(data)));
            OK(cuCtxSynchronize());
            for(int j=0;j<LIVE;j++){
                OK(cuGraphLaunch(e[j],s));
                expected+=(tag[j]+1)*N;
                OK(cuStreamSynchronize(s));
                OK(cuMemcpyDtoH(data,d,sizeof(data)));
                for(int w=0;w<WORDS;w++)if(data[w]!=expected){
                    fprintf(stderr,"MISMATCH gpu=%d round=%d j=%d w=%d got=%u expected=%u\n",id,round,j,w,data[w],expected);
                    return 3;
                }
            }
            QueryPerformanceCounter(&t1);
            printf("PASS gpu=%d round=%d verified=%d sum=%u elapsed_ms=%.3f\n",id,round,LIVE,expected,(t1.QuadPart-t0.QuadPart)*1e3/hz.QuadPart);
            fflush(stdout);
        }
        for(int j=0;j<LIVE;j++)OK(cuGraphExecDestroy(e[j]));
        for(int k=0;k<TYPES;k++)OK(cuGraphDestroy(graphs[k]));
        OK(cuStreamDestroy(s));
        OK(cuMemFree(d));
        OK(cuModuleUnload(mod));
    }
    return 0;
}
#endif


