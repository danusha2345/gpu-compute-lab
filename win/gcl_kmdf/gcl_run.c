#include <windows.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: gcl_run.exe <target.exe> [args...]\n");
        return 1;
    }
    const char *dll = "E:\\gpu-compute-lab\\win\\gcl_kmdf\\gcl_redirect.dll";
    char cmd[2048] = {0};
    for (int i = 1; i < argc; i++) {
        if (i > 1) strcat(cmd, " ");
        strcat(cmd, argv[i]);
    }
    STARTUPINFOA si = { sizeof(si) };
    PROCESS_INFORMATION pi = { 0 };
    if (!CreateProcessA(NULL, cmd, NULL, NULL, TRUE, CREATE_SUSPENDED, NULL, NULL, &si, &pi)) {
        fprintf(stderr, "CreateProcess failed err=%lu\n", GetLastError());
        return 2;
    }
    size_t dlen = strlen(dll) + 1;
    void *rem = VirtualAllocEx(pi.hProcess, NULL, dlen, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!rem || !WriteProcessMemory(pi.hProcess, rem, dll, dlen, NULL)) {
        TerminateProcess(pi.hProcess, 3);
        return 3;
    }
    LPTHREAD_START_ROUTINE ll = (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA");
    HANDLE th = CreateRemoteThread(pi.hProcess, NULL, 0, ll, rem, 0, NULL);
    if (!th) {
        TerminateProcess(pi.hProcess, 4);
        return 4;
    }
    WaitForSingleObject(th, INFINITE);
    CloseHandle(th);
    ResumeThread(pi.hThread);
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD ec = 0;
    GetExitCodeProcess(pi.hProcess, &ec);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return (int)ec;
}
