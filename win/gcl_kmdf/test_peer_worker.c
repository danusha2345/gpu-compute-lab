/* Host-only worker regression. Build with cl /O2 test_peer_worker.c zstd.lib */
#include <windows.h>
static BOOL WINAPI mock_io(HANDLE,DWORD,LPVOID,DWORD,LPVOID,DWORD,LPDWORD,LPOVERLAPPED);
#define DeviceIoControl mock_io
#include "gcl_nvcuda.c"
#undef DeviceIoControl
static unsigned seq, errors;
static BOOL WINAPI mock_io(HANDLE h,DWORD c,LPVOID in,DWORD n,LPVOID out,DWORD m,LPDWORD ret,LPOVERLAPPED ov) {
    GCL6_VRAM_XFER *x=in;
    unsigned k=++seq;
    if(c!=IOCTL_GCL6_VRAM_XFER || n!=sizeof(*x) || x->buf_id!=k ||
       x->offset!=16ULL*k || x->len!=16ULL*(1+k%127) ||
       x->user_ptr!=0x100000ULL+16ULL*k || x->is_write!=6) ++errors;
    if(k%32768==0) Sleep(2);
    if(k%257==0) SwitchToThread();
    x->rep=x->len-(k%113==0);
    return k%53!=0;
}
int main(void) {
    ensure_cs();
    g_ndevs=1;
    InitializeCriticalSection(&g_devs[0].dev_cs);
    g_devs[0].dev_cs_init=1;
    g_p2p_th=CreateThread(NULL,0,gcl_p2p_worker,&g_p2p_arg,0,NULL);
    if(!g_p2p_th)return 2;
    for(unsigned k=1;k<=250000;k++){
        if(k%16384==0) Sleep(2);
        g_p2p_arg.dstId=k;
        g_p2p_arg.dstOff=16ULL*k;
        g_p2p_arg.len=16ULL*(1+k%127);
        g_p2p_arg.dstUva=0x100000ULL+16ULL*k;
        gcl_p2p_signal(1,-1);
        if(gcl_p2p_finish()!=(k%53!=0 && k%113!=0) || errors || seq!=k)return 3;
    }
    InterlockedExchange(&g_p2p_arg.stop,1);
    gcl_p2p_signal(1,-1);
    if(WaitForSingleObject(g_p2p_th,5000)!=WAIT_OBJECT_0)return 4;
    CloseHandle(g_p2p_th);
    printf("PASS seq=%u errors=%u\n",seq,errors);
    return 0;
}
