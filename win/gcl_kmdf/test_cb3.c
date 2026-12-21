#include <cuda.h>
#include <stdio.h>
#define C(op) do{CUresult rc=(op);if(rc){fprintf(stderr,"line %d rc=%d %s\n",__LINE__,rc,#op);return 1;}}while(0)
int main(int argc,char**argv){
    if(argc!=2)return 2;
    CUcontext ctx[2];
    CUmodule mod[2];
    CUfunction fn[2];
    CUdeviceptr buf[2],w[2],b[2];
    unsigned v[2][256],bias[2]={41,41},out[256],bad=0;
    C(cuInit(0));
    for(int i=0;i<2;i++){
        CUdevice dev;
        char pci[32];
        C(cuDeviceGet(&dev,i));
        C(cuDeviceGetPCIBusId(pci,sizeof pci,dev));
        C(cuDevicePrimaryCtxRetain(&ctx[i],dev));
        C(cuCtxSetCurrent(ctx[i]));
        C(cuMemAlloc(&buf[i],(1+i)*1048576));
        C(cuModuleLoad(&mod[i],argv[1]));
        size_t n=0;
        C(cuModuleGetGlobal(&w[i],&n,mod[i],"weights"));
        if(n!=sizeof out)return 3;
        C(cuModuleGetGlobal(&b[i],&n,mod[i],"bias"));
        if(n!=sizeof(unsigned))return 4;
        C(cuModuleGetFunction(&fn[i],mod[i],"read_const"));
        printf("dev=%d pci=%s offsets=%lld\n",i,pci,(long long)(w[i]-b[i]));
        for(int j=0;j<256;j++)v[i][j]=(j==0)?13:0;
    }
    for(int r=0;r<10;r++){
        int i=r&1;
        C(cuCtxSetCurrent(ctx[i]));
        if(r>=2 && r<8){
            for(int j=0;j<256;j++)v[i][j]=10000*r+j;
            bias[i]=r+3;
            C(cuMemcpyHtoD(w[i],v[i],sizeof out));
            C(cuMemcpyHtoD(b[i],&bias[i],sizeof(unsigned)));
        }
        void *args[]={&buf[i]};
        C(cuLaunchKernel(fn[i],1,1,1,256,1,1,0,NULL,args,NULL));
        C(cuCtxSynchronize());
        C(cuMemcpyDtoH(out,buf[i],sizeof out));
        unsigned errors=0;
        for(int j=0;j<256;j++)errors+=out[j]!=(v[i][j]+bias[i]);
        printf("round=%d dev=%d first=%u expected=%u errors=%u\n",r,i,out[0],v[i][0]+bias[i],errors);
        bad+=errors;
    }
    for(int i=0;i<2;i++){
        C(cuCtxSetCurrent(ctx[i]));
        C(cuModuleUnload(mod[i]));
        C(cuMemFree(buf[i]));
        C(cuDevicePrimaryCtxRelease(i));
    }
    printf("mismatch=%u/2560\n",bad);
    return bad?5:0;
}
