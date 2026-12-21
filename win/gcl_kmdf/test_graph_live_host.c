/* Win64, CUDA 13.5. Run the same executable with each driver.
 * Verify that captured host pointers are read at launch, not at capture. */
#include <cuda.h>
#include <stdio.h>
#include <string.h>
#define OK(op) do { CUresult rc=(op); if(rc) { fprintf(stderr,"FAIL line %d rc=%d %s\n",__LINE__,(int)rc,#op); return 1; } } while(0)
int main(void) {
    CUdevice dev;
    CUcontext ctx;
    CUstream st;
    CUdeviceptr d;
    unsigned char *src, *dst;
    OK(cuInit(0));
    OK(cuDeviceGet(&dev,0));
    OK(cuDevicePrimaryCtxRetain(&ctx,dev));
    OK(cuCtxSetCurrent(ctx));
    OK(cuStreamCreate(&st,CU_STREAM_NON_BLOCKING));
    OK(cuMemAlloc(&d,4096));
    OK(cuMemAllocHost((void**)&src,4096));
    OK(cuMemAllocHost((void**)&dst,4096));
    int bad=0;
    for(int pitched=0;pitched<2;pitched++){
        CUgraph graph;
        CUgraphExec exec;
        CUDA_MEMCPY2D p={0};
        p.srcMemoryType=CU_MEMORYTYPE_HOST;
        p.srcHost=src+16; p.srcPitch=128;
        p.dstMemoryType=CU_MEMORYTYPE_DEVICE;
        p.dstDevice=d+32; p.dstPitch=160;
        p.WidthInBytes=96; p.Height=16;
        memset(src,0x55,4096);
        OK(cuStreamBeginCapture(st,CU_STREAM_CAPTURE_MODE_THREAD_LOCAL));
        OK(cuMemsetD8Async(d,0xaa,4096,st));
        if(pitched) {OK(cuMemcpy2DAsync(&p,st));}
        else {OK(cuMemcpyHtoDAsync(d,src,4096,st));}
        OK(cuMemcpyDtoHAsync(dst,d,4096,st));
        OK(cuStreamEndCapture(st,&graph));
        OK(cuGraphInstantiate(&exec,graph,0));
        OK(cuGraphDestroy(graph));
        for(int pass=0;pass<3;pass++){
            unsigned char expected[4096];
            for(int j=0;j<4096;j++)src[j]=(unsigned char)(pass*53+7*j+(j>>6));
            memset(dst,0xcc,4096);
            memset(expected,0xaa,4096);
            if(pitched)for(int y=0;y<16;y++)memcpy(expected+32+y*160,src+16+y*128,96);
            else memcpy(expected,src,4096);
            OK(cuGraphLaunch(exec,st));
            OK(cuStreamSynchronize(st));
            int mismatches=0;
            for(int j=0;j<4096;j++)mismatches+=expected[j]!=dst[j];
            printf("pitched=%d pass=%d mismatch=%d\n",pitched,pass,mismatches);
            bad+=mismatches;
        }
        OK(cuGraphExecDestroy(exec));
    }
    OK(cuStreamDestroy(st));
    OK(cuMemFreeHost(dst));
    OK(cuMemFreeHost(src));
    OK(cuMemFree(d));
    OK(cuDevicePrimaryCtxRelease(dev));
    return bad?2:0;
}
