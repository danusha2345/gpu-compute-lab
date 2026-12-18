#include <windows.h>
#include <newdev.h>
#include <stdio.h>
#pragma comment(lib, "newdev.lib")

int main(int argc, char **argv) {
    if (argc < 3) return 1;
    BOOL reboot = FALSE;
    if (!UpdateDriverForPlugAndPlayDevicesA(NULL, argv[1], argv[2], INSTALLFLAG_FORCE, &reboot)) {
        printf("UpdateDriverForPlugAndPlayDevices failed err=%lu\n", GetLastError());
        return 2;
    }
    printf("BIND_PCI_OK reboot=%d\n", (int)reboot);
    return 0;
}
