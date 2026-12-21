/* MSVC x64, CUDA 12.8 headers and cuda.lib. No static NVML imports.
 * test_nvml64.exe ABSOLUTE_PATH_TO_NVML_DLL
 * Compare by CUDA ordinal/PCI, not by NVML enumeration order.
 * DELTA reports baseline free minus allocated free, in bytes, advisory only.
 */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cuda.h>
#include <nvml.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <limits.h>
#include <stddef.h>

typedef nvmlReturn_t (*Init)(void);
typedef nvmlReturn_t (*Count)(unsigned *);
typedef nvmlReturn_t (*Handle)(unsigned, nvmlDevice_t *);
typedef nvmlReturn_t (*Pci)(nvmlDevice_t, nvmlPciInfo_t *);
typedef nvmlReturn_t (*Fields)(nvmlDevice_t, int, nvmlFieldValue_t *);
typedef nvmlReturn_t (*Mem)(nvmlDevice_t, nvmlMemory_t *);
typedef nvmlReturn_t (*Mem2)(nvmlDevice_t, nvmlMemory_v2_t *);
static Pci pci[3];
static Fields fields;
static Mem mem;
static Mem2 mem2;
static CUcontext ctx[2];
static nvmlDevice_t device[2];
static char bus[2][32];
static int errors;

#define CU(call) do { CUresult rc_ = (call); if (rc_) { \
    fprintf(stderr,"CUDA_ERROR line=%d rc=%d %s\n",__LINE__,(int)rc_,#call); exit(2); } } while (0)
#define NV(call) do { nvmlReturn_t rc_ = (call); if (rc_) { \
    fprintf(stderr,"NVML_ERROR line=%d rc=%d %s\n",__LINE__,(int)rc_,#call); exit(2); } } while (0)

static FARPROC getfn(HMODULE lib, const char *name) {
    FARPROC f = GetProcAddress(lib, name);
    if (!f) { fprintf(stderr,"MISSING %s\n",name); exit(2); }
    return f;
}

static int check_ctx(int i) {
    CUcontext current = NULL;
    CU(cuCtxGetCurrent(&current));
    if (current == ctx[i]) return 1;
    errors++;
    CU(cuCtxSetCurrent(ctx[i]));
    return 0;
}

static int same_bus(const char *a, const char *b) {
    unsigned d,busno,dev,f, d2,bus2,dev2,f2;
    char extra;
    return sscanf(a,"%x:%x:%x.%x%c",&d,&busno,&dev,&f,&extra)==4 &&
           sscanf(b,"%x:%x:%x.%x%c",&d2,&bus2,&dev2,&f2,&extra)==4 &&
           d==d2 && busno==bus2 && dev==dev2 && f==f2;
}

static void identify(nvmlDevice_t h, unsigned index) {
    union { nvmlPciInfo_t info; unsigned char bytes[96]; } buf;
    for (int v=0; v<3; v++) {
        memset(&buf,0xa5,sizeof buf);
        nvmlReturn_t r = pci[v](h,&buf.info);
        int end=96;
        while (end && buf.bytes[end-1]==0xa5) --end;
        printf("PCI nv=%u v=%d rc=%d end=%d ctx=%d hex=",index,v+1,(int)r,end,check_ctx(0));
        for (int k=0;k<68;k++) printf("%02X",(unsigned)buf.bytes[k]);
        putchar('\n');
        if (r || end>68) errors++;
        if (v!=2 || r) continue;
        char id[sizeof buf.info.busId+1];
        memcpy(id,buf.info.busId,sizeof buf.info.busId);
        id[sizeof buf.info.busId]=0;
        for (int i=0;i<2;i++) if (same_bus(id,bus[i])) {
            if (device[i]) { fprintf(stderr,"DUPLICATE PCI\n"); exit(2); }
            device[i]=h;
            printf("MAP nv=%u cuda=%d pci=%s\n",index,i,bus[i]);
        }
    }
}

static void check_fields(int i) {
    const unsigned ids[] = {NVML_FI_DEV_MEMORY_TEMP, NVML_FI_DEV_TOTAL_ENERGY_CONSUMPTION,
                            NVML_FI_DEV_NVLINK_THROUGHPUT_DATA_TX};
    const unsigned scopes[] = {0,0,UINT_MAX};
    nvmlFieldValue_t values[3]={0};
    for (int j=0;j<3;j++) {
        values[j].fieldId=ids[j];
        values[j].scopeId=scopes[j];
        values[j].nvmlReturn=(nvmlReturn_t)777;
    }
    nvmlReturn_t rc=fields(device[i],3,values);
    printf("FIELDS cuda=%d rc=%d ctx=%d\n",i,(int)rc,check_ctx(0));
    if (rc) errors++;
    for (int j=0;j<3;j++) {
        int same=values[j].fieldId==ids[j] && values[j].scopeId==scopes[j];
        int result=(int)values[j].nvmlReturn;
        printf("FIELD cuda=%d slot=%d want=%u:%u got=%u:%u kept=%d nvmlReturn=%d\n",
               i,j,ids[j],scopes[j],values[j].fieldId,values[j].scopeId,same,result);
        if (!same || result==777 || result<0 || result>NVML_ERROR_UNKNOWN) errors++;
    }
}

typedef struct { unsigned long long bytes[2]; int ok[2]; } Sample;

static Sample sample(int i, int cur, const char *phase) {
    nvmlMemory_t a={0};
    nvmlMemory_v2_t b={0};
    b.version=nvmlMemory_v2;
    nvmlReturn_t r1=mem(device[i],&a);
    int c1=check_ctx(cur);
    nvmlReturn_t r2=mem2(device[i],&b);
    int c2=check_ctx(cur);
    printf("MEM cur=%d cuda=%d phase=%s v1=%d v2=%d version=%08X ctx1=%d ctx2=%d\n",
           cur,i,phase,(int)r1,(int)r2,b.version,c1,c2);
    if (r1 || r2 || b.version!=nvmlMemory_v2) errors++;
    Sample s={{a.free,b.free},{r1==0,r2==0}};
    return s;
}

static void probe_alloc(int cur) {
    int other=1-cur;
    CUdeviceptr ptr=0;
    Sample before[2], after[2];
    CU(cuCtxSetCurrent(ctx[cur]));
    for (int i=0;i<2;i++) before[i]=sample(i,cur,"before");
    CU(cuCtxSetCurrent(ctx[other]));
    CU(cuMemAlloc(&ptr,256u*1024u*1024u));
    CU(cuCtxSynchronize());
    CU(cuCtxSetCurrent(ctx[cur]));
    for (int i=0;i<2;i++) after[i]=sample(i,cur,"allocated");
    for (int i=0;i<2;i++) {
        printf("DELTA cur=%d alloc=%d cuda=%d pci=%s",cur,other,i,bus[i]);
        for (int v=0;v<2;v++) {
            if (before[i].ok[v] && after[i].ok[v])
                printf(" v%d=%lld",v+1,(long long)before[i].bytes[v]-(long long)after[i].bytes[v]);
            else printf(" v%d=NA",v+1);
        }
        putchar('\n');
    }
    CU(cuCtxSetCurrent(ctx[other]));
    CU(cuMemFree(ptr));
    CU(cuCtxSynchronize());
    CU(cuCtxSetCurrent(ctx[cur]));
    for (int i=0;i<2;i++) sample(i,cur,"released");
}

int wmain(int argc, wchar_t **argv) {
    setvbuf(stdout,NULL,_IONBF,0);
    if (argc!=2 || !(wcsncmp(argv[1],L"\\\\",2)==0 ||
        (wcslen(argv[1])>=3 && argv[1][1]==L':' && (argv[1][2]==L'\\'||argv[1][2]==L'/')))) {
        fprintf(stderr,"usage: test_nvml64.exe ABSOLUTE_PATH_TO_NVML_DLL\n");
        return 2;
    }
    int n=0;
    CUdevice dev[2];
    CU(cuInit(0));
    CU(cuDeviceGetCount(&n));
    if (n!=2) { fprintf(stderr,"expected two CUDA GPUs, got %d\n",n); return 2; }
    for (int i=0;i<2;i++) {
        CU(cuDeviceGet(&dev[i],i));
        CU(cuDeviceGetPCIBusId(bus[i],sizeof bus[i],dev[i]));
        CU(cuDevicePrimaryCtxRetain(&ctx[i],dev[i]));
        CU(cuCtxSetCurrent(ctx[i]));
        CU(cuCtxSynchronize());
    }
    CU(cuCtxSetCurrent(ctx[0]));
    HMODULE lib=LoadLibraryExW(argv[1],NULL,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    if (!lib) {fprintf(stderr,"LoadLibraryEx failed error=%lu\n",GetLastError()); return 2;}
    wchar_t path[32768], requested[32768];
    DWORD got=GetModuleFileNameW(lib,path,32768), want=GetFullPathNameW(argv[1],32768,requested,NULL);
    if (!got || got>=32768 || !want || want>=32768 || _wcsicmp(requested,path)!=0) {
        fprintf(stderr,"NVML path mismatch\n");return 2;
    }
#pragma warning(push)
#pragma warning(disable:4191)
    Init init=(Init)getfn(lib,"nvmlInit_v2"), shutdown=(Init)getfn(lib,"nvmlShutdown");
    Count count=(Count)getfn(lib,"nvmlDeviceGetCount_v2");
    Handle handle=(Handle)getfn(lib,"nvmlDeviceGetHandleByIndex_v2");
    pci[0]=(Pci)getfn(lib,"nvmlDeviceGetPciInfo");
    pci[1]=(Pci)getfn(lib,"nvmlDeviceGetPciInfo_v2");
    pci[2]=(Pci)getfn(lib,"nvmlDeviceGetPciInfo_v3");
    fields=(Fields)getfn(lib,"nvmlDeviceGetFieldValues");
    mem=(Mem)getfn(lib,"nvmlDeviceGetMemoryInfo");
    mem2=(Mem2)getfn(lib,"nvmlDeviceGetMemoryInfo_v2");
#pragma warning(pop)
    NV(init());
    unsigned total=0;
    NV(count(&total));
    printf("ABI pci=%zu field=%zu ret_offset=%zu mem1=%zu mem2=%zu version=%08X count=%u ctx=%d\n",
           sizeof(nvmlPciInfo_t),sizeof(nvmlFieldValue_t),offsetof(nvmlFieldValue_t,nvmlReturn),
           sizeof(nvmlMemory_t),sizeof(nvmlMemory_v2_t),(unsigned)nvmlMemory_v2,total,check_ctx(0));
    if (total!=2) {fprintf(stderr,"expected two NVML GPUs\n");return 2;}
    for (unsigned j=0;j<total;j++) {
        nvmlDevice_t h=NULL;
        NV(handle(j,&h));
        identify(h,j);
    }
    if (!device[0] || !device[1] || device[0]==device[1]) {
        fprintf(stderr,"PCI mapping failed\n"); return 2;
    }
    for (int i=0;i<2;i++) {
        check_fields(i);
        nvmlMemory_v2_t bad={0};
        bad.version=(unsigned)nvmlMemory_v2 ^ 0x01000000u;
        nvmlReturn_t rc=mem2(device[i],&bad);
        printf("BADVER cuda=%d version=%08X rc=%d ctx=%d\n",i,bad.version,(int)rc,check_ctx(0));
        if (rc==NVML_SUCCESS) errors++;
    }
    for (int cur=0;cur<2;cur++) probe_alloc(cur);
    NV(shutdown());
    FreeLibrary(lib);
    CU(cuCtxSetCurrent(NULL));
    for (int i=0;i<2;i++) CU(cuDevicePrimaryCtxRelease(dev[i]));
    printf("DONE errors=%d\n",errors);
    return errors ? 1 : 0;
}
