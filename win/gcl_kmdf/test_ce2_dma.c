/* Compile x64 with cuda.lib. Measure pinned host DMA, not direct peer access. */
#include <cuda.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <windows.h>
#define C(op) do{CUresult rc=(op);if(rc){fprintf(stderr,"line %d rc=%d %s\n",__LINE__,rc,#op);return 1;}}while(0)
static int wait_dma(CUstream st,int poll) {
    if(!poll) return cuStreamSynchronize(st);
    ULONGLONG start=GetTickCount64();
    for(;;){
        CUresult rc=cuStreamQuery(st);
        if(rc!=CUDA_ERROR_NOT_READY)return rc;
        if(GetTickCount64()-start>5000)return 719;
        YieldProcessor();
    }
}
int main(void){
    const size_t sizes[]={65520,65536,65552,262144,1048576,4194304};
    const size_t cap=4194304+128;
    CUdevice dev[2];CUcontext ctx[2];CUstream st[2];CUdeviceptr buf[2];
    unsigned *src,*dst,*gold=(unsigned*)malloc(cap);
    if(!gold)return 3;
    LARGE_INTEGER hz,a,b;
    QueryPerformanceFrequency(&hz);
    C(cuInit(0));
    for(int i=0;i<2;++i){
        char pci[32];
        C(cuDeviceGet(dev+i,i));
        C(cuDeviceGetPCIBusId(pci,sizeof pci,dev[i]));
        C(cuDevicePrimaryCtxRetain(ctx+i,dev[i]));
        C(cuCtxSetCurrent(ctx[i]));
        C(cuStreamCreate(st+i,CU_STREAM_NON_BLOCKING));
        C(cuMemAlloc(buf+i,cap));
        printf("device=%d pci=%s\n",i,pci);
    }
    unsigned flags=CU_MEMHOSTALLOC_PORTABLE|CU_MEMHOSTALLOC_DEVICEMAP;
    C(cuMemHostAlloc((void**)&src,cap,flags));
    C(cuMemHostAlloc((void**)&dst,cap,flags));
    for(int i=0;i<2;i++){
        C(cuCtxSetCurrent(ctx[i]));
        CUdeviceptr tmp;
        C(cuMemHostGetDevicePointer(&tmp,src,0));
        C(cuMemHostGetDevicePointer(&tmp,dst,0));
        for(int poll=0;poll<=1;poll++)for(unsigned k=0;k<6;k++){
            size_t bytes=sizes[k],n=bytes/4;
            int loops=bytes>=1048576?32:128;
            double ticks=0;
            for(int r=-3;r<loops;r++){
                for(size_t j=0;j<n;j++)src[j+16]=(unsigned)j*10007U+17U*r+i+poll*31U;
                memcpy(gold,src+16,bytes);
                dst[15]=0x12345678;dst[n+16]=0x87654321;
                dst[16]=~src[16];dst[n+15]=~src[n+15];
                QueryPerformanceCounter(&a);
                C(cuMemcpyHtoDAsync(buf[i]+64,src+16,bytes,st[i]));
                C(wait_dma(st[i],poll));
                QueryPerformanceCounter(&b);
                double h2d=(double)(b.QuadPart-a.QuadPart);
                memset(src+16,0xa5,bytes);
                MemoryBarrier();
                QueryPerformanceCounter(&a);
                C(cuMemcpyDtoHAsync(dst+16,buf[i]+64,bytes,st[i]));
                C(wait_dma(st[i],poll));
                QueryPerformanceCounter(&b);
                if(r>=0)ticks+=h2d+(b.QuadPart-a.QuadPart);
                if(dst[15]!=0x12345678||dst[n+16]!=0x87654321||memcmp(dst+16,gold,bytes)){
                    printf("FAIL gpu=%d poll=%d bytes=%zu round=%d\n",i,poll,bytes,r);return 2;
                }
            }
            printf("PASS gpu=%d poll=%d bytes=%zu loops=%d us=%.3f\n",i,poll,bytes,loops,ticks*1e6/hz.QuadPart/loops);
            fflush(stdout);
        }
    }
    free(gold);
    C(cuMemFreeHost(dst));C(cuMemFreeHost(src));
    for(int i=0;i<2;i++){
        C(cuCtxSetCurrent(ctx[i]));
        C(cuMemFree(buf[i]));C(cuStreamDestroy(st[i]));
        C(cuDevicePrimaryCtxRelease(dev[i]));
    }
    return 0;
}
