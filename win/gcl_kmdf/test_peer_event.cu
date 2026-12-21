extern "C" __global__ void finish_later(unsigned *out, unsigned value) {
    unsigned long long start=clock64();
    while(clock64()-start<30000000ULL) {}
    *out=value;
}
