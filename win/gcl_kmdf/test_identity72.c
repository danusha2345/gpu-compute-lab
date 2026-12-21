// x64 CUDA Driver + NVML SDK smoke test. No contexts, allocations or kernels.
#define _CRT_SECURE_NO_WARNINGS
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cuda.h>
#include <nvml.h>
#define REQUIRE(c) do { if (!(c)) { fprintf(stderr,"FAIL line=%d check=%s\n",__LINE__,#c); return 1; } } while (0)
#define OK(call) do { int rc_=(int)(call); if(rc_) {fprintf(stderr,"FAIL line=%d api=%s rc=%d\n",__LINE__,#call,rc_);return 1;} } while(0)
#pragma warning(disable:4191)
#define API(mod,ret,id,args,symbol) ret (WINAPI *id) args = (ret (WINAPI *) args)GetProcAddress(mod,symbol); REQUIRE(id)
static HMODULE module(const char *name,int gcl){
    char path[MAX_PATH]={0}, expected[MAX_PATH]={0};
    HMODULE h=LoadLibraryExA(name,NULL,LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!h || !GetModuleFileNameA(h,path,MAX_PATH)) return NULL;
    printf("DLL %s\n",path);
    if(gcl){
        snprintf(expected,sizeof expected,"C:\\Temp\\id72\\%s",name);
        if(_stricmp(path,expected)) return NULL;
    }
    return h;
}
static void format_uuid(char out[41],const CUuuid *id){
    char *p=out;
    memcpy(p,"GPU-",4); p+=4;
    for(int k=0;k<16;k++){
        if(k==4||k==6||k==8||k==10) *p++='-';
        sprintf(p,"%02x",(unsigned char)id->bytes[k]); p+=2;
    }
}
int main(int argc,char **argv){
    if(argc<2 || argc>3 || (strcmp(argv[1],"native") && strcmp(argv[1],"gcl") && strcmp(argv[1],"badindex"))){
        fprintf(stderr,"usage: test_identity72.exe native | gcl [0000:BB:DD.F] | badindex\n");return 2;
    }
    int gcl=strcmp(argv[1],"native")!=0;
    const char *index=getenv("GCL6_KMDF_INDEX");
    HMODULE cu=module("nvcuda.dll",gcl), nv=module("nvml.dll",gcl);
    REQUIRE(cu && nv);
    REQUIRE((GetProcAddress(cu,"gclQueryPciIds")!=NULL)==gcl);
    API(cu,CUresult,init,(unsigned),"cuInit");
    API(cu,CUresult,count,(int*),"cuDeviceGetCount");
    API(cu,CUresult,get,(CUdevice*,int),"cuDeviceGet");
    API(cu,CUresult,pci,(char*,int,CUdevice),"cuDeviceGetPCIBusId");
    API(cu,CUresult,frompci,(CUdevice*,const char*),"cuDeviceGetByPCIBusId");
    API(cu,CUresult,uuid,(CUuuid*,CUdevice),"cuDeviceGetUuid");
    API(cu,CUresult,uuid2,(CUuuid*,CUdevice),"cuDeviceGetUuid_v2");
    API(nv,nvmlReturn_t,ninit,(void),"nvmlInit_v2");
    API(nv,nvmlReturn_t,nstop,(void),"nvmlShutdown");
    API(nv,nvmlReturn_t,ncount,(unsigned*),"nvmlDeviceGetCount_v2");
    API(nv,nvmlReturn_t,npci,(nvmlDevice_t,nvmlPciInfo_t*),"nvmlDeviceGetPciInfo_v3");
    API(nv,nvmlReturn_t,nfrompci,(const char*,nvmlDevice_t*),"nvmlDeviceGetHandleByPciBusId_v2");
    API(nv,nvmlReturn_t,nfromuuid,(const char*,nvmlDevice_t*),"nvmlDeviceGetHandleByUUID");
    API(nv,nvmlReturn_t,nuuid,(nvmlDevice_t,char*,unsigned),"nvmlDeviceGetUUID");
    int n=-1; unsigned nn=0;
    if(!strcmp(argv[1],"badindex")){
        REQUIRE(index && !strcmp(index,"invalid"));
        CUdevice dev=-1;
        int a=init(0), b=count(&n), c=get(&dev,0), d=ninit(), e=ncount(&nn);
        printf("BADINDEX init=%d count=%d get=%d nvinit=%d nvcount=%d\n",a,b,c,d,e);
        REQUIRE(a==CUDA_ERROR_INVALID_DEVICE && a==b && b==c && d && e);
        puts("PASS badindex");return 0;
    }
    if(gcl) REQUIRE((argc==2 && !index) || (argc==3 && index && (!strcmp(index,"0") || !strcmp(index,"1"))));
    OK(init(0)); OK(count(&n)); OK(ninit()); OK(ncount(&nn));
    printf("MODE=%s index=%s cuda=%d nvml=%u\n",argv[1],index?index:"all",n,nn);
    REQUIRE(n==(argc==3?1:2) && nn==(unsigned)n);
    CUuuid seen[2]={0};
    for(int i=0;i<n;++i){
        CUdevice dev=-1,other=-1; CUuuid u={0};
        nvmlDevice_t h=NULL,back=NULL; nvmlPciInfo_t info={0};
        char bus[64]={0},foreign[64],text[41],id[96]={0};
        unsigned d,b,s,f,nd,nb,ns,nf;
        OK(get(&dev,i)); OK(pci(bus,sizeof bus,dev)); OK(frompci(&other,bus)); REQUIRE(other==dev);
        REQUIRE(sscanf(bus,"%x:%x:%x.%x",&d,&b,&s,&f)==4 && !d && b<=255 && s<=31 && f<=7);
        if(argc==3) REQUIRE(!_stricmp(argv[2],bus));
        OK(uuid(&u,dev)); OK(uuid2(&seen[i],dev)); REQUIRE(!memcmp(&u,&seen[i],16));
        if(i) REQUIRE(memcmp(&u,&seen[0],16)!=0);
        if(gcl){
            unsigned char expected[16]="GCL6WIN-";
            expected[14]=(unsigned char)b; expected[15]=(unsigned char)((s<<3)|f);
            REQUIRE(!memcmp(expected,&u,16));
        } else REQUIRE(memcmp(&u,"GCL6WIN-",8)!=0);
        format_uuid(text,&u);
        OK(nfrompci(bus,&h)); REQUIRE(h); OK(npci(h,&info));
        REQUIRE(sscanf(info.busId,"%x:%x:%x.%x",&nd,&nb,&ns,&nf)==4 && nd==d && nb==b && ns==s && nf==f);
        OK(nuuid(h,id,sizeof id)); REQUIRE(!_stricmp(id,text));
        OK(nfromuuid(id,&back)); REQUIRE(back==h);
        snprintf(foreign,sizeof foreign,"0001:%02X:%02X.%X",b,s,f);
        int foreign_cu=frompci(&other,foreign), foreign_nv=nfrompci(foreign,&back);
        printf("IDENTITY ordinal=%d pci=%s uuid=%s nvml=%s roundtrip=1 foreign_cuda=%d foreign_nvml=%d\n",i,bus,text,id,foreign_cu,foreign_nv);
        if(gcl) REQUIRE(foreign_cu==CUDA_ERROR_INVALID_DEVICE && foreign_nv==NVML_ERROR_NOT_FOUND);
    }
    nvmlDevice_t bad=NULL;
    int missing=nfromuuid("GPU-00000000-0000-0000-0000-000000000000",&bad);
    printf("unknown_uuid=%d\n",missing); REQUIRE(missing!=0);
    if(gcl){
        char out[96]={0};
        int invalid=nuuid((nvmlDevice_t)(UINT_PTR)(n+1),out,sizeof out);
        printf("invalid_handle_uuid=%d\n",invalid);
        REQUIRE(invalid!=0 && missing==NVML_ERROR_NOT_FOUND);
    }
    OK(nstop()); puts("PASS identity");return 0;
}
