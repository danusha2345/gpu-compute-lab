#ifndef GCL_WIN_SHIM_WINIOCTL_H
#define GCL_WIN_SHIM_WINIOCTL_H
#ifndef FILE_DEVICE_UNKNOWN
#define FILE_DEVICE_UNKNOWN 0x00000022U
#endif
#ifndef METHOD_BUFFERED
#define METHOD_BUFFERED 0U
#endif
#ifndef METHOD_NEITHER
#define METHOD_NEITHER 3U
#endif
#ifndef FILE_ANY_ACCESS
#define FILE_ANY_ACCESS 0U
#endif
#ifndef CTL_CODE
#define CTL_CODE(DeviceType, Function, Method, Access) \
    (((uint32_t)(DeviceType) << 16) | ((uint32_t)(Access) << 14) | ((uint32_t)(Function) << 2) | (uint32_t)(Method))
#endif
#endif
