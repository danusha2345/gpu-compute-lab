/* Compile as x64 C against cuda.lib. Pass the sm_86 test_context_constants cubin. */
#include <cuda.h>
#include <stdio.h>
#define OK(op) do { CUresult rc=(op); if(rc) { fprintf(stderr,"FAIL line %d rc=%d %s\n",__LINE__,(int)rc,#op); return 1; } } while(0)
int main(int argc,char **argv){
    if(argc!=2)return 2;
    CUcontext ctx[2];
    CUdevice dev[2];
    CUdeviceptr buf[2],table[2];
    CUlibrary lib;
    CUkernel kernel;
    unsigned src[2][1024],out[1024];
    OK(cuInit(0));
    for(int i=1;i>=0;--i){
        OK(cuDeviceGet(dev+i,i));
        OK(cuDevicePrimaryCtxRetain(ctx+i,dev[i]));
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuMemAlloc(buf+i,(1+i)*1048576));
    }
    OK(cuLibraryLoadFromFile(&lib,argv[1],NULL,NULL,0,NULL,NULL,0));
    OK(cuLibraryGetKernel(&kernel,lib,"read_lookup"));
    for(int i=0;i<2;++i){
        size_t bytes=0;
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuLibraryGetGlobal(table+i,&bytes,lib,"lookup"));
        if(bytes!=sizeof(out))return 3;
        printf("dev=%d lookup=%llx\n",i,(unsigned long long)table[i]);
        for(int j=0;j<1024;++j)src[i][j]=(i+1)*71237u+j;
        OK(cuMemcpyHtoD(table[i],src[i],sizeof(out)));
    }
    for(int r=0;r<4;++r){
        int i=r&1;
        CUfunction f;
        void *args[]={buf+i};
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuKernelGetFunction(&f,kernel));
        OK(cuLaunchKernel(f,4,1,1,256,1,1,0,NULL,args,NULL));
        OK(cuCtxSynchronize());
        OK(cuMemcpyDtoH(out,buf[i],sizeof(out)));
        int errors=0;
        for(int j=0;j<1024;++j)errors+=(out[j]!=(src[i][j]^0xabcdef01u));
        printf("round=%d dev=%d mismatch=%d\n",r,i,errors);
        if(errors)return 4;
    }
    OK(cuLibraryUnload(lib));
    for(int i=0;i<2;++i){
        OK(cuCtxSetCurrent(ctx[i]));
        OK(cuMemFree(buf[i]));
        OK(cuDevicePrimaryCtxRelease(dev[i]));
    }
    return 0;
}
