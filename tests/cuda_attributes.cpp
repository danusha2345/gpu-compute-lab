#include <windows.h>
#include <stdio.h>
#include <cuda.h>
#define GET(x) auto x = reinterpret_cast<decltype(&::x)>(GetProcAddress(lib,#x)); if(!x) return 4
#define ATTR(x) {CU_DEVICE_ATTRIBUTE_##x,#x}
int main(int argc, char **argv){
    if(argc!=2) return 2;
    HMODULE lib=LoadLibraryA(argv[1]);
    if(!lib) return 3;
    GET(cuInit); GET(cuDeviceGetCount); GET(cuDeviceGet); GET(cuDeviceGetPCIBusId); GET(cuDeviceGetAttribute);
    int n=0;
    if(cuInit(0)||cuDeviceGetCount(&n)||n<1) return 5;
    struct {CUdevice_attribute attr;const char *name;} list[]={
        ATTR(GPU_OVERLAP),ATTR(SURFACE_ALIGNMENT),ATTR(MULTIPROCESSOR_COUNT),ATTR(GLOBAL_MEMORY_BUS_WIDTH),ATTR(L2_CACHE_SIZE),
        ATTR(CLOCK_RATE),ATTR(MEMORY_CLOCK_RATE),ATTR(MAX_THREADS_PER_MULTIPROCESSOR),
        ATTR(MAX_BLOCKS_PER_MULTIPROCESSOR),ATTR(MAX_SHARED_MEMORY_PER_MULTIPROCESSOR),
        ATTR(MAX_SHARED_MEMORY_PER_BLOCK_OPTIN),ATTR(RESERVED_SHARED_MEMORY_PER_BLOCK),
        ATTR(MAX_PERSISTING_L2_CACHE_SIZE),ATTR(MAX_ACCESS_POLICY_WINDOW_SIZE),
        ATTR(PAGEABLE_MEMORY_ACCESS_USES_HOST_PAGE_TABLES),ATTR(PAGEABLE_MEMORY_ACCESS),
        ATTR(ASYNC_ENGINE_COUNT),ATTR(STREAM_PRIORITIES_SUPPORTED),ATTR(CONCURRENT_KERNELS),
        ATTR(COMPUTE_CAPABILITY_MAJOR),ATTR(COMPUTE_CAPABILITY_MINOR)};
    puts("ordinal,pci,attribute,name,result,value");
    for(int i=0;i<n;++i){
        CUdevice dev;
        char pci[64];
        if(cuDeviceGet(&dev,i)||cuDeviceGetPCIBusId(pci,sizeof pci,dev)) return 6;
        for(auto a:list){
            int v=-1;
            CUresult r=cuDeviceGetAttribute(&v,a.attr,dev);
            printf("%d,%s,%d,%s,%d,%d\n",i,pci,(int)a.attr,a.name,(int)r,v);
        }
    }
    return 0;
}
