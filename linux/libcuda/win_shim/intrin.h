#ifndef GCL_WIN_SHIM_INTRIN_H
#define GCL_WIN_SHIM_INTRIN_H
#include <x86intrin.h>
#ifndef _ReturnAddress
#define _ReturnAddress() __builtin_return_address(0)
#endif
#endif
