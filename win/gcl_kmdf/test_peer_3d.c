/* Windows x64, CUDA Driver API 13.5. Build with the same SDK for both drivers:
 * cl /O2 /W4 /I"%CUDA_PATH%\include" peer3d69.c /link /LIBPATH:"%CUDA_PATH%\lib\x64" cuda.lib
 * Default: valid DEVICE copies only. --edges: GCL validation only, no graph launches.
 * Exit 0 all checks passed, 1 copy/validation failure, 2 setup or incomplete run.
 * Use a 15 s external timeout too: a blocked driver call cannot be cancelled here.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cuda.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { CAP = (12 << 20) + 4096, PAD = 256, GUARD = 0xA5 };
typedef struct {
    const char *name;
    size_t width, rows, depth;
    size_t sp, sh, sx, sy, sz;
    size_t dp, dh, dx, dy, dz;
} Shape;
static const Shape shapes[] = {
    {"dense",65536,16,4, 65536,16,0,0,0, 65536,16,0,0,0},
    {"pitch",1024,9,3, 1280,13,16,1,1, 1536,15,32,3,2},
    {"many",253,129,3, 384,143,5,4,1, 512,151,9,3,2},
    {"flat",1024,23,1, 1280,0,9,0,0, 1536,0,8,0,0},
    {"slice",4096,7,5, 4096,9,0,1,1, 4096,10,0,3,1},
    {"tile",65532,145,1, 65536,145,1,0,0, 65856,145,3,0,0},
    {"flat3d",4092,25,11, 4096,25,1,0,0, 4352,25,3,0,0},
    {"odd",4093,7,3, 4352,10,1,2,2, 4608,12,3,4,1}
};
static const char *modes[] = {"sync","async","graph"};
static CUcontext ctx[2];
static CUdevice dev[2];
static CUdeviceptr buf[2];
static CUstream stream[2];
static unsigned char *src, *expected, *actual;
static LARGE_INTEGER freq;
static ULONGLONG start;
static int failed, tests;

static int check(CUresult rc, int line, const char *op) {
    if (rc == CUDA_SUCCESS) return 1;
    printf("ERROR line=%d rc=%d op=%s\n",line,(int)rc,op);
    failed=1;
    return 0;
}
#define OK(call) check((call),__LINE__,#call)
#define NEED(call) do { if (!OK(call)) return 0; } while (0)

static CUDA_MEMCPY3D_PEER make_copy(int i, const Shape *s) {
    int j=1-i;
    CUDA_MEMCPY3D_PEER p={0};
    p.srcMemoryType=CU_MEMORYTYPE_DEVICE;
    p.dstMemoryType=CU_MEMORYTYPE_DEVICE;
    p.srcDevice=buf[i]+PAD; p.dstDevice=buf[j]+PAD;
    p.srcContext=ctx[i]; p.dstContext=ctx[j];
    p.srcPitch=s->sp; p.srcHeight=s->sh;
    p.srcXInBytes=s->sx; p.srcY=s->sy; p.srcZ=s->sz;
    p.dstPitch=s->dp; p.dstHeight=s->dh;
    p.dstXInBytes=s->dx; p.dstY=s->dy; p.dstZ=s->dz;
    p.WidthInBytes=s->width; p.Height=s->rows; p.Depth=s->depth;
    return p;
}

static int setup(void) {
    int count=0;
    NEED(cuInit(0));
    NEED(cuDeviceGetCount(&count));
    if (count!=2 || !QueryPerformanceFrequency(&freq)) return 0;
    for (int i=0;i<2;++i) {
        char pci[32];
        NEED(cuDeviceGet(&dev[i],i));
        NEED(cuDeviceGetPCIBusId(pci,sizeof pci,dev[i]));
        NEED(cuDevicePrimaryCtxRetain(&ctx[i],dev[i]));
        NEED(cuCtxSetCurrent(ctx[i]));
        NEED(cuStreamCreate(&stream[i],CU_STREAM_NON_BLOCKING));
        NEED(cuMemAlloc(&buf[i],CAP));
        printf("GPU ordinal=%d pci=%s\n",i,pci);
    }
    src=(unsigned char *)malloc(CAP);
    expected=(unsigned char *)malloc(CAP);
    actual=(unsigned char *)malloc(CAP);
    return src && expected && actual;
}

static void cleanup(void) {
    for (int i=0;i<2;++i) if (ctx[i]) {
        if (OK(cuCtxSetCurrent(ctx[i]))) {
            OK(cuCtxSynchronize());
            if (stream[i]) OK(cuStreamDestroy(stream[i]));
            if (buf[i]) OK(cuMemFree(buf[i]));
        }
        OK(cuCtxSetCurrent(NULL));
        OK(cuDevicePrimaryCtxRelease(dev[i]));
    }
    free(src); free(expected); free(actual);
}

static int upload(int i) {
    NEED(cuCtxSetCurrent(ctx[1-i]));
    memset(actual,GUARD,CAP);
    NEED(cuMemcpyHtoD(buf[1-i],actual,CAP));
    NEED(cuCtxSynchronize());
    NEED(cuCtxSetCurrent(ctx[i]));
    NEED(cuMemcpyHtoD(buf[i],src,CAP));
    NEED(cuCtxSynchronize());
    return 1;
}

static int capture(int i, const CUDA_MEMCPY3D_PEER *p, CUgraphExec *exec) {
    CUgraph graph=NULL;
    NEED(cuCtxSetCurrent(ctx[i]));
    NEED(cuStreamBeginCapture(stream[i],CU_STREAM_CAPTURE_MODE_THREAD_LOCAL));
    CUresult copy=cuMemcpy3DPeerAsync(p,stream[i]);
    CUresult end=cuStreamEndCapture(stream[i],&graph);
    int ok=OK(copy);
    if (!OK(end) || !graph) ok=0;
    if (ok) ok=OK(cuGraphInstantiate(exec,graph,0));
    if (graph && !OK(cuGraphDestroy(graph))) ok=0;
    return ok;
}

static int transfer(int i, int mode, const Shape *s, int pass,
                    const CUDA_MEMCPY3D_PEER *p, CUgraphExec exec) {
    const size_t bytes=s->width*s->rows*s->depth;
    /* Pattern changes for every replay. Guard markers occur only outside payload. */
    memset(src,0xCC,CAP);
    memset(expected,GUARD,CAP);
    for (size_t z=0;z<s->depth;++z) for (size_t y=0;y<s->rows;++y) {
        size_t a=PAD+((s->sz+z)*s->sh+s->sy+y)*s->sp+s->sx;
        size_t b=PAD+((s->dz+z)*s->dh+s->dy+y)*s->dp+s->dx;
        if (a+s->width>CAP || b+s->width>CAP) return 0;
        for (size_t x=0;x<s->width;++x) {
            unsigned char v=(unsigned char)(x*73+(x>>8)+17*y+37*z+71*i+43*(size_t)pass);
            src[a+x]=(v==GUARD) ? 0x5A : v;
        }
        memcpy(expected+b,src+a,s->width);
    }
    if (!upload(i)) return 0;
    LARGE_INTEGER a,b;
    QueryPerformanceCounter(&a);
    CUresult copy=mode==0 ? cuMemcpy3DPeer(p) :
                  mode==1 ? cuMemcpy3DPeerAsync(p,stream[i]) : cuGraphLaunch(exec,stream[i]);
    CUresult source=mode==0 ? cuCtxSynchronize() : cuStreamSynchronize(stream[i]);
    NEED(cuCtxSetCurrent(ctx[1-i]));
    CUresult target=cuCtxSynchronize();
    QueryPerformanceCounter(&b);
    if (source || target) {
        printf("SYNC_ERROR src=%d mode=%s shape=%s copy=%d source=%d target=%d\n",
               i,modes[mode],s->name,(int)copy,(int)source,(int)target);
        return 0;
    }
    memset(actual,0,CAP);
    NEED(cuMemcpyDtoH(actual,buf[1-i],CAP));
    NEED(cuCtxSynchronize());
    size_t bad=0, guard=0, first=CAP;
    for (size_t x=0;x<CAP;++x) if (actual[x]!=expected[x]) {
        if (first==CAP) first=x;
        if (expected[x]==GUARD) ++guard; else ++bad;
    }
    const double us=(double)(b.QuadPart-a.QuadPart)*1e6/(double)freq.QuadPart;
    printf("COPY src=%d dst=%d mode=%s shape=%s pass=%d bytes=%zu rc=%d us=%.3f bad=%zu guard=%zu first=%lld\n",
           i,1-i,modes[mode],s->name,pass,bytes,(int)copy,us,bad,guard,first==CAP ? -1LL : (long long)first);
    ++tests;
    if (copy || bad || guard) failed=1;
    return 1;
}

static int valid_cases(void) {
    for (int i=0;i<2;i++) for (int k=0;k<8;k++) for (int mode=0;mode<3;mode++) {
        if (GetTickCount64()-start>=12000) return 0;
        const Shape *s=&shapes[k];
        CUDA_MEMCPY3D_PEER p=make_copy(i,s);
        CUgraphExec exec=NULL;
        if (mode==2 && !capture(i,&p,&exec)) {
            printf("CAPTURE_ERROR src=%d shape=%s\n",i,s->name);
            failed=1;
            if (exec) OK(cuGraphExecDestroy(exec));
            continue;
        }
        int ok=1;
        for (int pass=1;pass<=(mode==2 ? 2 : 1);++pass) {
            if (!transfer(i,mode,s,pass,&p,exec)) { ok=0; break; }
        }
        if (exec) {
            NEED(cuCtxSetCurrent(ctx[i]));
            NEED(cuGraphExecDestroy(exec));
        }
        if (!ok) return 0;
    }
    return 1;
}

/* Use only a verified GCL entry point for negative tests. A native or
 * ambiguous dispatch table is refused before any invalid descriptor is used. */
typedef CUresult (CUDAAPI *SyncFn)(const CUDA_MEMCPY3D_PEER *);
typedef CUresult (CUDAAPI *AsyncFn)(const CUDA_MEMCPY3D_PEER *,CUstream);
static int edges(void) {
    void *s=NULL,*a=NULL;
    HMODULE mod=NULL;
    CUdriverProcAddressQueryResult status;
    NEED(cuGetProcAddress("cuMemcpy3DPeer",&s,CUDA_VERSION,CU_GET_PROC_ADDRESS_DEFAULT,&status));
    NEED(cuGetProcAddress("cuMemcpy3DPeerAsync",&a,CUDA_VERSION,CU_GET_PROC_ADDRESS_DEFAULT,&status));
    if (!s || !a || !GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,(LPCSTR)s,&mod) ||
        !GetProcAddress(mod,"gclQueryPciIds") ||
        (void *)GetProcAddress(mod,"cuMemcpy3DPeer")!=s ||
        (void *)GetProcAddress(mod,"cuMemcpy3DPeerAsync")!=a) {
        fprintf(stderr,"EDGE_REFUSED GCL exports not verified\n"); return 0;
    }
    const Shape edge_shape={"edge",32,1,1,64,1,0,0,0,64,1,0,0,0};
    const char *label[]={"src_pitch","dst_pitch","src_overrun","dst_overrun"};
    memset(src,0x73,CAP);
    for (int i=0;i<2;++i) for (int mode=0;mode<2;++mode) {
        for (int kind=0;kind<4;++kind) {
            if (GetTickCount64()-start>=12000 || !upload(i)) return 0;
            CUDA_MEMCPY3D_PEER p=make_copy(i,&edge_shape);
            if (kind==0) p.srcPitch=16;
            if (kind==1) p.dstPitch=16;
            if (kind==2) p.srcDevice=buf[i]+CAP-16;
            if (kind==3) p.dstDevice=buf[1-i]+CAP-16;
            CUresult r=mode ? ((AsyncFn)a)(&p,stream[i]) : ((SyncFn)s)(&p);
            printf("EDGE src=%d dst=%d mode=%s case=%s rc=%d expected=%d\n",
                   i,1-i,modes[mode],label[kind],(int)r,(int)CUDA_ERROR_INVALID_VALUE);
            ++tests;
            if (r!=CUDA_ERROR_INVALID_VALUE) { failed=1; return 0; }
            NEED(cuStreamSynchronize(stream[i]));
            NEED(cuCtxSetCurrent(ctx[1-i]));
            NEED(cuCtxSynchronize());
            memset(actual,0,CAP);
            NEED(cuMemcpyDtoH(actual,buf[1-i],CAP));
            NEED(cuCtxSynchronize());
            for (size_t x=0;x<CAP;x++) if (actual[x]!=GUARD) {
                printf("EDGE_CHANGED offset=%zu\n",x); return 0;
            }
        }
    }
    return 1;
}

int main(int argc,char **argv) {
    int edge=argc==2 && !strcmp(argv[1],"--edges");
    if (argc!=1 && !edge) return 2;
    setvbuf(stdout,NULL,_IONBF,0);
    start=GetTickCount64();
    int complete=setup() && (edge ? edges() : valid_cases());
    cleanup();
    int expected_count=edge ? 16 : 64;
    int rc=!complete ? 2 : (failed || tests!=expected_count ? 1 : 0);
    printf("DONE edges=%d cases=%d expected=%d rc=%d elapsed_ms=%llu\n",edge,tests,expected_count,rc,
           (unsigned long long)(GetTickCount64()-start));
    return rc;
}


