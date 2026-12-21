/* Host-only H.264 metadata regression. Build as C with MSVC or GCC. */
#include <stdio.h>
#include "gcl_h264_cavlc.h"
#define CHECK(v) do { if(!(v)) {fprintf(stderr,"FAIL line=%d\n",__LINE__);return 1;} } while(0)
int main(void) {
    const uint32_t cases[][4] = {
        {1280,720,30,1}, {1920,1080,30000,1001}, {640,360,24000,1001},
        {854,480,25,1}, {3840,2160,60,1}, {64,64,1,1}
    };
    for (size_t j=0;j<sizeof(cases)/sizeof(cases[0]);j++) {
        const uint32_t *c=cases[j];
        uint8_t bytes[256]={0};
        size_t used=gcl_h264_write_sps_pps(bytes,sizeof(bytes),c[0],c[1],c[2],c[3]);
        CHECK(used>10 && used<=sizeof(bytes) && bytes[4]==0x67);
        size_t end=5;
        while(end+4<used && memcmp(bytes+end,"\0\0\0\1",4)) end++;
        CHECK(end+4<used && bytes[end+4]==0x68);
        int w=0,h=0,square=0;
        uint32_t n=0,d=0;
        CHECK(!gcl_h264_parse_sps(bytes+5,end-5,&w,&h,&n,&d,&square));
        CHECK(w==(int)c[0] && h==(int)c[1] && n==c[2] && d==c[3] && square);
        printf("PASS %dx%d %u/%u square=%d\n",w,h,n,d,square);
    }
    return 0;
}
