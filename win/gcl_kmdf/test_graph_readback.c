/* Compile as x64 C with cuda.lib. Use graph_add from test_graph_update.c. */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cuda.h>
#define OK(op) do{CUresult r=(op);if(r){fprintf(stderr,"FAIL line=%d rc=%d %s\n",__LINE__,(int)r,#op);return 1;}}while(0)
enum { RUNS=201, MAX_BYTES=65536 };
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
        char bus[64];
        OK(cuDeviceGet(&dev,id));
        OK(cuDeviceGetPCIBusId(bus,sizeof bus,dev));
        OK(cuDevicePrimaryCtxRetain(&ctx,dev));
        OK(cuCtxSetCurrent(ctx));
        OK(cuModuleLoad(&mod,argv[1]));
        OK(cuModuleGetFunction(&fn,mod,"graph_add"));
        OK(cuMemAlloc(&d,MAX_BYTES));
        OK(cuStreamCreate(&s,CU_STREAM_NON_BLOCKING));
        unsigned char *buf,*in;
        OK(cuMemAllocHost((void**)&buf,MAX_BYTES+64));
        OK(cuMemAllocHost((void**)&in,MAX_BYTES));
        const int sizes[]={128,6272,65536,6271};
        for(int k=0;k<4;k++){
            int n=sizes[k];
            CUgraph graph;CUgraphExec exec;
            unsigned inc=1;
            void *args[]={&d,&inc};
            OK(cuStreamBeginCapture(s,CU_STREAM_CAPTURE_MODE_THREAD_LOCAL));
            for(int j=0;j<22;j++)OK(cuLaunchKernel(fn,1,1,1,32,1,1,0,s,args,NULL));
            OK(cuMemcpyDtoHAsync(buf+16,d,n,s));
            OK(cuStreamEndCapture(s,&graph));
            OK(cuGraphInstantiateWithFlags(&exec,graph,0));
            OK(cuGraphDestroy(graph));
            double times[RUNS];
            for(int run=-5;run<RUNS;run++){
                for(int j=0;j<(n+3)/4;j++)((unsigned*)in)[j]=j*98761u+(run+6)*4099u+id;
                memset(buf,0x53,n+32);
                OK(cuMemcpyHtoD(d,in,(n+3)&~3));
                OK(cuCtxSynchronize());
                QueryPerformanceCounter(&t0);
                OK(cuGraphLaunch(exec,s));
                OK(cuStreamSynchronize(s));
                QueryPerformanceCounter(&t1);
                if(run>=0)times[run]=(t1.QuadPart-t0.QuadPart)*1e6/hz.QuadPart;
                for(int j=0;j<32;j++)((unsigned*)in)[j]+=22;
                if(memcmp(in,buf+16,n)){fprintf(stderr,"MISMATCH %d %d %d\n",id,n,run);return 3;}
                for(int j=0;j<16;j++)if(buf[j]!=0x53||buf[n+16+j]!=0x53)return 4;
            }
            qsort(times,RUNS,sizeof(double),cmp);
            printf("PASS pci=%s bytes=%d median_us=%.2f p95_us=%.2f verified=%d\n",bus,n,times[100],times[190],RUNS+5);
            fflush(stdout);
            OK(cuGraphExecDestroy(exec));
        }
        OK(cuMemFreeHost(in)); OK(cuMemFreeHost(buf));
        OK(cuStreamDestroy(s));OK(cuMemFree(d));OK(cuModuleUnload(mod));
    }
    return 0;
}
