#include <stdio.h>
#include <cuda.h>
int main(void) {
    int n = 0;
    if (cuInit(0) || cuDeviceGetCount(&n) || n < 1) return 1;
    for (int i = 0; i < n; ++i) {
        char s[64];
        CUdevice dev;
        if (cuDeviceGet(&dev, i) || cuDeviceGetPCIBusId(s, sizeof s, dev)) return 2;
        printf("%d %s\n", i, s);
    }
    return 0;
}
