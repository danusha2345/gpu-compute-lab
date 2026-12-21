/* Test CPU -> GPU 0 -> GPU 1 -> CPU over one portable, mapped allocation.
 * This is host RAM. It does not demonstrate a remote GPU VRAM load. */
#include <cuda.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#define OK(op) do { CUresult rc=(op); if(rc) { fprintf(stderr,"FAIL line %d rc=%d %s\n",__LINE__,(int)rc,#op); return 1; } } while(0)
int main(int argc,char **argv){
    int raw=argc==3 && !strcmp(argv[2],"--raw");
    if(argc!=2 && !raw)return 2;
    CUdevice dev[2];
    CUcontext ctx[2];
    CUmodule mod[2];
    CUfunction kernel[2];
    CUdeviceptr ptr[2];
    OK(cuInit(0));
    for(int i=1;i>=0;i--){
        OK(cuDeviceGet(&dev[i],i));
        OK(cuDevicePrimaryCtxRetain(&ctx[i],dev[i]));
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuModuleLoad(&mod[i],argv[1]));
        OK(cuModuleGetFunction(&kernel[i],mod[i],"portable_transform"));
    }
    unsigned *p=NULL;
    enum { N=4096 };
    OK(cuMemHostAlloc((void**)&p,(N+2)*sizeof(*p),CU_MEMHOSTALLOC_PORTABLE|CU_MEMHOSTALLOC_DEVICEMAP));
    for(int i=0;i<2;i++){
        OK(cuCtxSetCurrent(ctx[i]));
        /* Raw UVA mode exercises the host address directly, without first
         * creating a mapping via cuMemHostGetDevicePointer on the peer. */
        if(raw){ptr[i]=(CUdeviceptr)(uintptr_t)p;continue;}
        CUresult rc=cuMemHostGetDevicePointer(&ptr[i],p,0);
        printf("map device=%d rc=%d\n",i,(int)rc);
        if(rc){OK(cuMemFreeHost(p)); return 3;}
    }
    for(unsigned round=0;round<4;round++){
        for(unsigned j=0;j<N+2;++j)p[j]=j*71u+round;
        for(int k=0;k<2;k++){
            int i=k^(round&1);
            OK(cuCtxSetCurrent(ctx[i]));
            CUdeviceptr start=ptr[i]+sizeof(*p);
            unsigned mask=(i+1)*12345u+round;
            void *args[]={&start,&mask};
            OK(cuLaunchKernel(kernel[i],16,1,1,256,1,1,0,NULL,args,NULL));
            OK(cuCtxSynchronize());
            unsigned errors=0;
            for(unsigned j=0;j<N+2;++j){
                unsigned want=j*71u+round;
                if(j && j<=N){
                    want ^= mask+(j-1)*13u;
                    if(k) want ^= ((2-i)*12345u+round)+(j-1)*13u;
                }
                errors+=p[j]!=want;
            }
            printf("round=%u device=%d checked=%u mismatch=%u\n",round,i,N+2,errors);
            if(errors){OK(cuMemFreeHost(p));return 4;}
        }
    }
    OK(cuMemFreeHost(p));
    for(int i=0;i<2;i++){
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuModuleUnload(mod[i]));
        OK(cuDevicePrimaryCtxRelease(dev[i]));
    }
    return 0;
}
