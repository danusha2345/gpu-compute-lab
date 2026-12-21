/* GCL6 Win64 host regression. Build from the MSVC x64 developer prompt:
 * cl /nologo /O2 /I"%CUDA_PATH%\include" test_cuda_graph_api.c
 * Run in the GCL6 DLL directory. Pass --gpu for real memset replay/readback.
 * No system DLL lookup, cuInit or device access in the default path. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cuda.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

typedef char batch_abi[sizeof(CUDA_MEMCPY3D_BATCH_OP_v1)==112 ? 1 : -1];
typedef char memset_abi[offsetof(CUgraphNodeParams, memset)==16 ? 1 : -1];
typedef char memcpy_abi[offsetof(CUgraphNodeParams, memcpy.copyParams)==32 ? 1 : -1];

#define CHECK(x) do { if (!(x)) { fprintf(stderr,"FAIL line %d %s\n",__LINE__,#x); return 1; } } while(0)
#define EXPECT(expr,want) do { CUresult got_=(expr); if(got_!=(want)){fprintf(stderr,"FAIL line %d %s got %d expected %d\n",__LINE__,#expr,(int)got_,(int)(want));return 1;} } while(0)
#define OK(expr) EXPECT(expr,CUDA_SUCCESS)
#define API(name,...) CUresult (CUDAAPI *p_##name)(__VA_ARGS__)=(void*)GetProcAddress(lib,#name); CHECK(p_##name)
#define P(name) p_##name

int main(int argc, char **argv) {
    int gpu=argc==2 && !strcmp(argv[1],"--gpu");
    CHECK(argc==1 || gpu);
    HMODULE lib=LoadLibraryA(".\\nvcuda.dll");
    CHECK(lib);
    printf("CUDA header %d, batch %zu, GPU %d\n",CUDA_VERSION,sizeof(CUDA_MEMCPY3D_BATCH_OP_v1),gpu);
    API(cuGetProcAddress,const char*,void**,int,unsigned long long);
    API(cuGraphCreate,CUgraph*,unsigned);
    API(cuGraphDestroy,CUgraph);
    API(cuGraphAddNode,CUgraphNode*,CUgraph,const CUgraphNode*,size_t,CUgraphNodeParams*);
    API(cuGraphNodeSetParams,CUgraphNode,CUgraphNodeParams*);
    API(cuGraphExecNodeSetParams,CUgraphExec,CUgraphNode,CUgraphNodeParams*);
    API(cuGraphMemsetNodeGetParams,CUgraphNode,CUDA_MEMSET_NODE_PARAMS_v1*);
    API(cuGraphInstantiate,CUgraphExec*,CUgraph,unsigned long long);
    API(cuGraphExecDestroy,CUgraphExec);
    API(cuGraphNodeGetEnabled,CUgraphExec,CUgraphNode,unsigned*);
    API(cuGraphNodeSetEnabled,CUgraphExec,CUgraphNode,unsigned);
    API(cuGraphExecUpdate,CUgraphExec,CUgraph,CUgraphNode*,CUgraphExecUpdateResult*);
    API(cuGraphExecUpdate_v2,CUgraphExec,CUgraph,CUgraphExecUpdateResultInfo*);
    API(cuGraphGetNodes,CUgraph,CUgraphNode*,size_t*);
    API(cuStreamCreate,CUstream*,unsigned);
    API(cuStreamDestroy_v2,CUstream);
    API(cuStreamBeginCapture_v2,CUstream,int);
    API(cuStreamIsCapturing,CUstream,int*);
    API(cuStreamEndCapture,CUstream,CUgraph*);
    API(cuMemsetD8Async,CUdeviceptr,unsigned char,size_t,CUstream);
    API(cuMemcpy3DBatchAsync_v2,size_t,CUDA_MEMCPY3D_BATCH_OP_v1*,unsigned long long,CUstream);
    API(cuMemcpy3DBatchAsync,size_t,CUDA_MEMCPY3D_BATCH_OP_v1*,size_t*,unsigned long long,CUstream);

    CUdeviceptr d=0x100000000ULL;
    CUcontext ctx=NULL;
    if(gpu){
        API(cuInit,unsigned);
        API(cuCtxCreate_v2,CUcontext*,unsigned,CUdevice);
        API(cuMemAlloc_v2,CUdeviceptr*,size_t);
        OK(P(cuInit)(0));
        OK(P(cuCtxCreate_v2)(&ctx,0,0));
        OK(P(cuMemAlloc_v2)(&d,256));
    }
    void *addr=NULL;
    OK(P(cuGetProcAddress)("cuGraphExecUpdate",&addr,10020,0));
    CHECK(addr==(void*)P(cuGraphExecUpdate));
    OK(P(cuGetProcAddress)("cuGraphExecUpdate",&addr,12000,0));
    CHECK(addr==(void*)P(cuGraphExecUpdate_v2));
    OK(P(cuGetProcAddress)("cuMemcpy3DBatchAsync",&addr,13000,0));
    CHECK(addr==(void*)P(cuMemcpy3DBatchAsync_v2));
    OK(P(cuGetProcAddress)("cuMemcpy3DBatchAsync",&addr,12080,0));
    CHECK(addr==(void*)P(cuMemcpy3DBatchAsync));
    puts("PASS versioned dispatch");

    CUgraph g=NULL, empty=NULL;
    CUgraphNode node=NULL;
    CUgraphExec ex=NULL;
    CUgraphNodeParams params={0};
    CUDA_MEMSET_NODE_PARAMS_v1 m={0};
    OK(P(cuGraphCreate)(&g,0));
    OK(P(cuGraphCreate)(&empty,0));
    params.type=CU_GRAPH_NODE_TYPE_MEMSET;
    params.memset.dst=d;
    params.memset.ctx=ctx;
    params.memset.width=64;
    params.memset.height=1;
    params.memset.pitch=64;
    params.memset.elementSize=1;
    params.memset.value=0x12;
    OK(P(cuGraphAddNode)(&node,g,NULL,0,&params));
    OK(P(cuGraphMemsetNodeGetParams)(node,&m));
    CHECK(m.dst==d && m.width==64 && m.height==1 && m.value==0x12 && m.elementSize==1 && m.pitch==64);
    params.memset.value=0x34;
    params.memset.dst=d+64;
    OK(P(cuGraphNodeSetParams)(node,&params));
    OK(P(cuGraphMemsetNodeGetParams)(node,&m));
    CHECK(m.dst==d+64 && m.value==0x34 && m.width==64);
    OK(P(cuGraphInstantiate)(&ex,g,0));
    CUgraphExecUpdateResultInfo info={0};
    CUgraphExecUpdateResult res=CU_GRAPH_EXEC_UPDATE_SUCCESS;
    CUgraphNode errorNode=NULL;
    EXPECT(P(cuGraphExecUpdate)(ex,empty,&errorNode,&res),910);
    CHECK(res==CU_GRAPH_EXEC_UPDATE_ERROR_TOPOLOGY_CHANGED);
    EXPECT(P(cuGraphExecUpdate_v2)(ex,empty,&info),910);
    CHECK(info.result==CU_GRAPH_EXEC_UPDATE_ERROR_TOPOLOGY_CHANGED);
    OK(P(cuGraphExecUpdate_v2)(ex,g,&info));
    CHECK(info.result==CU_GRAPH_EXEC_UPDATE_SUCCESS);
    puts("PASS graph update v1/v2 mismatch 910 and compatible update");
    params.memset.value=0x56;
    OK(P(cuGraphExecNodeSetParams)(ex,node,&params));
    OK(P(cuGraphMemsetNodeGetParams)(node,&m));
    CHECK(m.value==0x34);
    unsigned enabled=2;
    OK(P(cuGraphNodeGetEnabled)(ex,node,&enabled));
    CHECK(enabled==1);
    OK(P(cuGraphNodeSetEnabled)(ex,node,0));
    OK(P(cuGraphNodeGetEnabled)(ex,node,&enabled));
    CHECK(enabled==0);
    if(gpu){
        API(cuGraphLaunch,CUgraphExec,CUstream);
        API(cuCtxSynchronize,void);
        API(cuMemcpyDtoH_v2,void*,CUdeviceptr,size_t);
        API(cuMemsetD8_v2,CUdeviceptr,unsigned char,size_t);
        unsigned char bytes[256];
        OK(P(cuMemsetD8_v2)(d,0xaa,sizeof(bytes)));
        for(unsigned pass=0;pass<2;pass++){
            OK(P(cuGraphNodeSetEnabled)(ex,node,pass));
            OK(P(cuGraphLaunch)(ex,NULL));
            OK(P(cuCtxSynchronize)());
            OK(P(cuMemcpyDtoH_v2)(bytes,d,sizeof(bytes)));
            for(size_t i=0;i<sizeof(bytes);++i) CHECK(bytes[i]==((pass && i>=64 && i<128)?0x56:0xaa));
        }
        puts("PASS GPU replay enabled/disabled byte readback");
    }
    OK(P(cuGraphNodeSetEnabled)(ex,node,1));
    OK(P(cuGraphNodeGetEnabled)(ex,node,&enabled));
    CHECK(enabled==1);
    OK(P(cuGraphExecDestroy)(ex));
    OK(P(cuGraphDestroy)(g));
    OK(P(cuGraphDestroy)(empty));
    puts("PASS memset add/set/exec-set and enable state");

    CUstream a=NULL,b=NULL;
    int status=-1;
    size_t count=0;
    OK(P(cuStreamCreate)(&a,CU_STREAM_NON_BLOCKING));
    OK(P(cuStreamCreate)(&b,CU_STREAM_NON_BLOCKING));
    OK(P(cuStreamBeginCapture_v2)(a,0));
    OK(P(cuStreamIsCapturing)(a,&status)); CHECK(status==1);
    OK(P(cuStreamIsCapturing)(b,&status)); CHECK(status==0);
    EXPECT(P(cuStreamEndCapture)(b,&g),903);
    OK(P(cuMemsetD8Async)(d,9,16,a));
    OK(P(cuStreamEndCapture)(a,&g));
    OK(P(cuGraphGetNodes)(g,NULL,&count)); CHECK(count==1);
    OK(P(cuStreamIsCapturing)(a,&status)); CHECK(status==0);
    OK(P(cuGraphDestroy)(g));
    OK(P(cuStreamDestroy_v2)(a));
    OK(P(cuStreamDestroy_v2)(b));
    puts("PASS stream capture ownership");

    unsigned char src[96],dst[96],expected[96];
    for(size_t i=0;i<sizeof(src);i++) src[i]=(unsigned char)(i+1);
    memset(dst,0xcc,sizeof(dst)); memset(expected,0xcc,sizeof(expected));
    CUDA_MEMCPY3D_BATCH_OP_v1 ops[2]={0};
    ops[0].src.type=ops[0].dst.type=CU_MEMCPY_OPERAND_TYPE_POINTER;
    ops[0].src.op.ptr.ptr=(CUdeviceptr)(uintptr_t)src;
    ops[0].dst.op.ptr.ptr=(CUdeviceptr)(uintptr_t)dst;
    ops[0].src.op.ptr.rowLength=11; ops[0].src.op.ptr.layerHeight=3;
    ops[0].dst.op.ptr.rowLength=12; ops[0].dst.op.ptr.layerHeight=4;
    ops[0].extent.width=7; ops[0].extent.height=2; ops[0].extent.depth=2;
    ops[0].srcAccessOrder=CU_MEMCPY_SRC_ACCESS_ORDER_STREAM;
    ops[1]=ops[0]; ops[1].extent.depth=0;
    size_t bad=99;
    EXPECT(P(cuMemcpy3DBatchAsync)(2,ops,&bad,0,NULL),CUDA_ERROR_INVALID_VALUE);
    CHECK(bad==1 && !memcmp(dst,expected,sizeof(dst)));
    OK(P(cuMemcpy3DBatchAsync_v2)(1,ops,0,NULL));
    for(size_t z=0;z<2;z++) for(size_t y=0;y<2;y++)
        memcpy(expected+48*z+12*y,src+33*z+11*y,7);
    CHECK(!memcmp(dst,expected,sizeof(dst)));
    puts("PASS batch preflight and 2-layer host copy with padding");
    if (gpu) {
        API(cuMemFree_v2,CUdeviceptr);
        API(cuCtxDestroy_v2,CUcontext);
        OK(P(cuMemFree_v2)(d));
        OK(P(cuCtxDestroy_v2)(ctx));
    }
    puts("GCL_CUDA_GRAPH_API_PASS");
    return 0;
}
