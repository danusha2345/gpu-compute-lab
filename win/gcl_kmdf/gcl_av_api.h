#pragma once
#include <stdint.h>
typedef int (*gcl_av_emit)(void *,int,int,const uint8_t *,int,const uint8_t *,int,
                           const uint8_t *,int,int64_t,int);
typedef int (*gcl_av_support)(int);
typedef void *(*gcl_av_open)(int);
typedef void (*gcl_av_close)(void *);
typedef int (*gcl_av_push)(void *,const uint8_t *,unsigned,int64_t,gcl_av_emit,void *);