/* Build the matching cubin for sm_86, pass its path. */
#include <cuda.h>
#include <stdio.h>
#define C(op) do{CUresult r=(op);if(r){fprintf(stderr,"FAIL line=%d rc=%d %s\n",__LINE__,r,#op);return 1;}}while(0)
#define R(label,op) do{CUresult r=(op);printf("%s=%d\n",label,(int)r);}while(0)
int main(int argc,char **argv){
 if(argc!=2)return 2;
 CUcontext ctx[2];CUstream s[2];CUevent ev[2],timed[2];
 CUdeviceptr buf[2];CUfunction fn[2];CUmodule mod[2];
 C(cuInit(0));
 for(int i=0;i<2;i++){
    CUdevice dev;char bus[32];
    C(cuDeviceGet(&dev,i));
    C(cuDeviceGetPCIBusId(bus,sizeof bus,dev));
    C(cuDevicePrimaryCtxRetain(&ctx[i],dev));C(cuCtxSetCurrent(ctx[i]));
    printf("dev=%d pci=%s\n",i,bus);
    C(cuStreamCreate(&s[i],CU_STREAM_NON_BLOCKING));
    C(cuEventCreate(&ev[i],CU_EVENT_DISABLE_TIMING));
    C(cuEventCreate(&timed[i],0));
    C(cuMemAlloc(&buf[i],4096));
    C(cuModuleLoad(&mod[i],argv[1]));
    C(cuModuleGetFunction(&fn[i],mod[i],"finish_later"));
 }
 float ms=0;
 CUevent bad=NULL;
 R("create_unknown",cuEventCreate(&bad,128));if(bad)C(cuEventDestroy(bad));
 bad=NULL;R("create_ipc_timed",cuEventCreate(&bad,CU_EVENT_INTERPROCESS));if(bad)C(cuEventDestroy(bad));
 for(int i=0;i<2;i++){
    int j=1-i;
    printf("from=%d\n",i);
    C(cuCtxSetCurrent(ctx[i]));
    R("query_fresh",cuEventQuery(timed[i]));
    R("elapsed_fresh",cuEventElapsedTime(&ms,timed[i],timed[i]));
    C(cuEventRecord(timed[i],s[i]));C(cuEventSynchronize(timed[i]));
    R("elapsed_self",cuEventElapsedTime(&ms,timed[i],timed[i]));
    C(cuEventRecord(ev[i],s[i]));C(cuEventSynchronize(ev[i]));
    R("elapsed_disabled",cuEventElapsedTime(&ms,ev[i],ev[i]));
    R("record_flags",cuEventRecordWithFlags(ev[i],s[i],128));
    R("wait_flags",cuStreamWaitEvent(s[i],ev[i],128));
    for(unsigned k=0;k<3;k++){
        unsigned v=911+100*i+k,got=0;
        C(cuCtxSetCurrent(ctx[i]));
        C(cuEventRecord(ev[i],s[i]));
        C(cuEventSynchronize(ev[i]));
        void *args[]={buf+i,&v};
        C(cuLaunchKernel(fn[i],1,1,1,32,1,1,0,s[i],args,NULL));
        CUresult busy=cuStreamQuery(s[i]);
        C(cuCtxSetCurrent(ctx[j]));
        CUresult earlier=cuEventQuery(ev[i]);
        CUresult timed_query=cuEventQuery(timed[i]);
        printf("busy=%d earlier=%d timed=%d\n",busy,earlier,timed_query);
        C(cuCtxSetCurrent(ctx[i]));
        C(cuEventRecord(ev[i],s[i]));
        C(cuCtxSetCurrent(ctx[j]));
        C(cuStreamWaitEvent(s[j],ev[i],0));
        C(cuMemcpyPeerAsync(buf[j],ctx[j],buf[i],ctx[i],4,s[j]));
        C(cuStreamSynchronize(s[j]));
        C(cuMemcpyDtoH(&got,buf[j],4));
        printf("round=%u got=%u expected=%u\n",k,got,v);
        if(got!=v)return 3;
    }
    R("record_foreign",cuEventRecord(ev[i],s[j]));
    R("record_foreign_default",cuEventRecord(ev[i],NULL));
    R("wait_foreign",cuStreamWaitEvent(s[j],ev[i],0));
    C(cuCtxSetCurrent(ctx[i]));C(cuEventRecord(ev[i],s[i]));C(cuEventSynchronize(ev[i]));
 }
 R("elapsed_cross",cuEventElapsedTime(&ms,timed[0],timed[1]));
 for(int i=0;i<2;i++){
    C(cuCtxSetCurrent(ctx[i]));C(cuCtxSynchronize());
    C(cuEventDestroy(ev[i]));C(cuEventDestroy(timed[i]));
    C(cuStreamDestroy(s[i]));C(cuModuleUnload(mod[i]));
    C(cuMemFree(buf[i]));C(cuDevicePrimaryCtxRelease(i));
 }
 return 0;
}
