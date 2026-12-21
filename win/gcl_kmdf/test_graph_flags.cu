// Finite GPU-side wait. The host grants permission only after both cards report ready.
extern "C" __global__ void portable_flag(volatile unsigned *p,unsigned id) {
    p[16+id]=1;
    __threadfence_system();
    unsigned long long start=clock64();
    while (!p[0] && clock64()-start<180000000ULL) {}
    p[32+id]=p[0];
    __threadfence_system();
}
