/* Build with cl /O2 /I"%CUDA_PATH%\include" test_context_copy.c "%CUDA_PATH%\lib\x64\cuda.lib"
 * Alternate contexts. Validate both destinations even when GPU VAs overlap. */
#include <cuda.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define OK(op) do { CUresult rc=(op); if(rc) { fprintf(stderr,"FAIL line %d rc=%d %s\n",__LINE__,(int)rc,#op); return 1; } } while(0)
enum { N=1048576, REPS=128 };
static unsigned char expected[2][N],out[N];
int main(void){
    CUcontext ctx[2];
    CUdevice dev[2];
    CUdeviceptr buf[2];
    LARGE_INTEGER t0,t1,f;
    QueryPerformanceFrequency(&f);
    OK(cuInit(0));
    for(int i=0;i<2;++i){
        OK(cuDeviceGet(dev+i,i));
        OK(cuDevicePrimaryCtxRetain(ctx+i,dev[i]));
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuMemAlloc(buf+i,2*N+i*4096));
        for(unsigned j=0;j<N;++j) expected[i][j]=(unsigned char)(j*31+i*117);
        OK(cuMemcpyHtoD(buf[i],expected[i],N));
        memset(out,0,N);
        OK(cuMemcpyHtoD(buf[i]+N,out,N));
        printf("dev=%d va=%llx\n",i,(unsigned long long)buf[i]);
    }
    for(int r=0;r<4;++r){
        int i=r&1,ordinal=-1;
        size_t bytes=0;
        CUdeviceptr base=0;
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuPointerGetAttribute(&ordinal,CU_POINTER_ATTRIBUTE_DEVICE_ORDINAL,buf[i]+32));
        OK(cuMemGetAddressRange(&base,&bytes,buf[i]+32));
        printf("dev=%d ordinal=%d bytes=%zu\n",i,ordinal,bytes);
        if(ordinal!=i || base!=buf[i] || bytes<2*N+i*4096)return 2;
        expected[i][r]^=0xff;
        OK(cuMemcpyHtoD(buf[i],expected[i],N));
        OK(cuMemcpy(buf[i]+N,buf[i],N));
        OK(cuCtxSynchronize());
        QueryPerformanceCounter(&t0);
        for(int k=0;k<REPS;++k)OK(cuMemcpy(buf[i]+N,buf[i],N));
        OK(cuCtxSynchronize());
        QueryPerformanceCounter(&t1);
        OK(cuMemcpyDtoH(out,buf[i]+N,N));
        if(memcmp(out,expected[i],N))return 3;
        printf("round=%d dev=%d MiB/s=%.2f mismatch=0\n",r,i,REPS*(double)f.QuadPart/(t1.QuadPart-t0.QuadPart));
    }
    for(int i=0;i<2;++i){
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuMemFree(buf[i]));
        OK(cuDevicePrimaryCtxRelease(dev[i]));
    }
    return 0;
}

