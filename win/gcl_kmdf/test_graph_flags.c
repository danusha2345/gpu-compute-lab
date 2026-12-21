#include <windows.h>
#include <stdio.h>
#include <cuda.h>
#define OK(x) do {CUresult rc=(x);if(rc){fprintf(stderr,"line %d rc %d\n",__LINE__,(int)rc);return 1;}}while(0)
int main(int argc,char **argv){
    if(argc!=2)return 2;
    CUdevice dev[2]; CUcontext ctx[2]; CUmodule mod[2]; CUfunction fn[2];
    CUstream s[2]; CUdeviceptr va[2]; CUgraph g[2]; CUgraphExec e[2];
    volatile unsigned *p=NULL;
    OK(cuInit(0));
    for(unsigned i=0;i<2;i++){
        OK(cuDeviceGet(dev+i,i));
        OK(cuDevicePrimaryCtxRetain(ctx+i,dev[i]));
        OK(cuCtxSetCurrent(ctx[i]));
        if(!i)OK(cuMemHostAlloc((void**)&p,4096,CU_MEMHOSTALLOC_PORTABLE|CU_MEMHOSTALLOC_DEVICEMAP));
        OK(cuMemHostGetDevicePointer(va+i,(void*)p,0));
        OK(cuModuleLoad(mod+i,argv[1]));
        OK(cuModuleGetFunction(fn+i,mod[i],"portable_flag"));
        OK(cuStreamCreate(s+i,CU_STREAM_NON_BLOCKING));
        void *args[]={va+i,&i};
        OK(cuStreamBeginCapture(s[i],CU_STREAM_CAPTURE_MODE_THREAD_LOCAL));
        OK(cuLaunchKernel(fn[i],1,1,1,1,1,1,0,s[i],args,NULL));
        OK(cuStreamEndCapture(s[i],g+i));
        OK(cuGraphInstantiateWithFlags(e+i,g[i],0));
    }
    int failed=0;
    for(unsigned r=0;r<4;r++){
        p[0]=p[16]=p[17]=p[32]=p[33]=0;
        MemoryBarrier();
        for(unsigned j=0;j<2;j++){
            unsigned i=j^(r&1);
            OK(cuCtxSetCurrent(ctx[i]));
            OK(cuGraphLaunch(e[i],s[i]));
            CUresult rc=cuStreamQuery(s[i]);
            if(rc!=CUDA_ERROR_NOT_READY && rc!=CUDA_SUCCESS)return 3;
        }
        ULONGLONG t=GetTickCount64();
        while((!p[16] || !p[17]) && GetTickCount64()-t<250) YieldProcessor();
        int ready=p[16] && p[17];
        InterlockedExchange((volatile LONG*)p,(LONG)(100+r));
        for(unsigned i=0;i<2;i++){
            OK(cuCtxSetCurrent(ctx[i]));
            OK(cuStreamSynchronize(s[i]));
        }
        printf("round=%u ready=%d want=%u gpu0=%u gpu1=%u\n",r,ready,r+100,p[32],p[33]);
        failed|=!ready || p[32]!=100+r || p[33]!=100+r;
    }
    for(int i=1;i>=0;i--){
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuGraphExecDestroy(e[i]));
        OK(cuGraphDestroy(g[i]));
        OK(cuStreamDestroy(s[i]));
        OK(cuModuleUnload(mod[i]));
    }
    OK(cuMemFreeHost((void*)p));
    for(int i=1;i>=0;i--)OK(cuDevicePrimaryCtxRelease(dev[i]));
    return failed?4:0;
}
