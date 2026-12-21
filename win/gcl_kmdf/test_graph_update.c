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
enum { N=16, RUNS=101, WORDS=32 };
static int cmp(const void *x,const void *y){
    double a=*(const double*)x,b=*(const double*)y;
    return (a>b)-(a<b);
}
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
        for(int update=0;update<2;update++){
            CUgraph graph; CUgraphExec exec; CUgraphNode nodes[N];
            CUDA_KERNEL_NODE_PARAMS p={0};
            unsigned inc=1;
            void *args[]={&d,&inc};
            p.func=fn;p.kernelParams=args;
            p.gridDimX=p.gridDimY=p.gridDimZ=p.blockDimY=p.blockDimZ=1;
            p.blockDimX=WORDS;
            OK(cuGraphCreate(&graph,0));
            for(int j=0;j<N;j++)
                OK(cuGraphAddKernelNode(nodes+j,graph,j?nodes+j-1:NULL,j?1:0,&p));
            OK(cuGraphInstantiateWithFlags(&exec,graph,0));
            unsigned data[WORDS]={0},expected=0;
            OK(cuMemcpyHtoD(d,data,sizeof(data)));
            OK(cuCtxSynchronize());
            for(int change=0;change<2;change++){
                double us[RUNS];
                for(int r=-3;r<RUNS;r++){
                    inc=change?(unsigned)(r+5):1;
                    QueryPerformanceCounter(&t0);
                    if(update){
                        if(change)OK(cuGraphKernelNodeSetParams(nodes[7],&p));
                        CUgraphExecUpdateResultInfo info={0};
                        OK(cuGraphExecUpdate(exec,graph,&info));
                        if(info.result!=CU_GRAPH_EXEC_UPDATE_SUCCESS)return 4;
                    }else OK(cuGraphExecKernelNodeSetParams(exec,nodes[7],&p));
                    OK(cuGraphLaunch(exec,s));
                    OK(cuStreamSynchronize(s));
                    QueryPerformanceCounter(&t1);
                    if(r>=0)us[r]=(t1.QuadPart-t0.QuadPart)*1e6/hz.QuadPart;
                    expected+=N-1+inc;
                    OK(cuMemcpyDtoH(data,d,sizeof(data)));
                    for(int j=0;j<WORDS;j++)if(data[j]!=expected){
                        fprintf(stderr,"MISMATCH gpu=%d update=%d change=%d r=%d j=%d got=%u expected=%u\n",id,update,change,r,j,data[j],expected);
                        return 3;
                    }
                }
                qsort(us,RUNS,sizeof(double),cmp);
                printf("PASS gpu=%d update=%d change=%d verified=%d median_us=%.2f\n",id,update,change,RUNS+3,us[RUNS/2]);
                fflush(stdout);
            }
            OK(cuGraphExecDestroy(exec));
            OK(cuGraphDestroy(graph));
        }
        OK(cuStreamDestroy(s));
        OK(cuMemFree(d));
        OK(cuModuleUnload(mod));
    }
    return 0;
}
#endif
