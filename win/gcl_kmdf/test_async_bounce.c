/* Build x64 with cl /O2 /I"%CUDA_PATH%\include" test_async_bounce.c "%CUDA_PATH%\lib\x64\cuda.lib" */
#include <cuda.h>
#include <stdio.h>
#include <string.h>
#define OK(op) do{CUresult r_=(op); if(r_){fprintf(stderr,"FAIL line %d rc=%d\n",__LINE__,(int)r_);return 1;}}while(0)
static unsigned char ref[131072],got[131072];
int main(void){
    int fail=0;
    OK(cuInit(0));
    for(int i=0;i<2;++i){
        CUdevice dev;
        CUcontext c;
        CUstream q;
        CUdeviceptr a,b;
        unsigned char *p;
        OK(cuDeviceGet(&dev,i));
        OK(cuDevicePrimaryCtxRetain(&c,dev));
        OK(cuCtxSetCurrent(c));
        OK(cuStreamCreate(&q,CU_STREAM_NON_BLOCKING));
        OK(cuMemAlloc(&a,sizeof(ref)));
        OK(cuMemAlloc(&b,sizeof(ref)));
        OK(cuMemHostAlloc((void**)&p,sizeof(ref),CU_MEMHOSTALLOC_DEVICEMAP));
        const int sizes[]={16,4096,65520,65536,131072};
        for(int s=0;s<5;++s)for(int barrier=0;barrier<=1;++barrier){
            int n=sizes[s],bad=0,stale=0;
            for(int k=0;k<8;++k){
                for(int j=0;j<n;++j)ref[j]=(unsigned char)(k*17+j*31+i);
                memset(p,0xcd,n);
                OK(cuMemcpyHtoD(a,ref,n));
                OK(cuMemcpyDtoHAsync(p,a,n,q));
                if(barrier)OK(cuStreamSynchronize(q));
                OK(cuMemcpyHtoDAsync(b,p,n,q));
                OK(cuStreamSynchronize(q));
                OK(cuMemcpyDtoH(got,b,n));
                bad+=memcmp(got,ref,n)!=0;
                stale+=memcmp(p,ref,n)!=0;
            }
            printf("dev=%d bytes=%d barrier=%d bad=%d host=%d\n",i,n,barrier,bad,stale);
            fflush(stdout);
            fail+=bad+stale;
        }
        OK(cuStreamDestroy(q));
        OK(cuMemFreeHost(p));
        OK(cuMemFree(a));OK(cuMemFree(b));
        OK(cuDevicePrimaryCtxRelease(dev));
    }
    return fail?2:0;
}
