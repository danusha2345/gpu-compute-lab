/* Host regression. Compile alongside the decoder headers with cl /O2. */
#include "gcl_nvcuvid.c"
#define CHECK(c) do { if(!(c)){fprintf(stderr,"FAIL line %d\n",__LINE__);return 1;} } while(0)
static int calls;
static int CUDAAPI picture(void *user, GCL_CUVIDPICPARAMS *p) {
    ++calls;
    return p->nNumSlices==2 && p->pic_width_in_mbs==3 && p->frame_height_in_mbs==2;
}
int main(void) {
    _putenv_s("GCL6_CUVID_STRICT","1");
    _putenv_s("GCL6_CUVID_SW_H264","");
    GCL_CUVIDPARSERPARAMS args={0};
    args.CodecType=4;
    args.pfnDecodePicture=picture;
    for(int test=0;test<6;++test) {
        void *obj=NULL;
        CHECK(!cuvidCreateVideoParser(&obj,&args));
        uint8_t bytes[256]={0};
        size_t hdr=gcl_h264_write_sps_pps(bytes,sizeof bytes,48,32,30000,1001);
        CHECK(hdr>8 && hdr<128);
        if(test==1)bytes[7]=31; /* other level */
        if(test==2)bytes[hdr-1]^=1; /* other PPS */
        if(test==3)bytes[hdr-3]|=0x20; /* CABAC */
        GCL_CUVIDSOURCEDATAPACKET packet={0,(ULONG)hdr,bytes,0};
        CHECK(!cuvidParseVideoData(obj,&packet));
        gcl_bw_t bw;
        gcl_bw_init(&bw,bytes,sizeof bytes);
        for(int i=0;i<2;++i){
            gcl_bw_startcode(&bw,0x65);
            gcl_bw_ue(&bw,i*(test==4 ? 2 : 3));
            gcl_bw_ue(&bw,test==5 ? 1 : 7);
            gcl_bw_ue(&bw,0);
            gcl_bw_put(&bw,0,4);
            gcl_bw_rbsp_trailing(&bw);
        }
        packet.payload_size=(ULONG)bw.pos;
        CUresult rc=cuvidParseVideoData(obj,&packet);
        CHECK(test ? rc!=0 : rc==0);
        CHECK(calls==1 && !((gcl_parser_t*)obj)->mf);
        CHECK(!cuvidDestroyVideoParser(obj));
    }
    puts("PASS separate headers, row geometry, foreign SPS/PPS, CABAC and B-slice rejection in strict mode");
    return 0;
}
