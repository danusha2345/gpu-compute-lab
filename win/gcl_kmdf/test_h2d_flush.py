"""Isolate the large pinned H2D prerequisite block and inject flush errors.
Run with Python 3 and gcc or cl on PATH. No GPU or installed driver needed.
"""
import os,shutil,subprocess,sys,tempfile
from pathlib import Path
s=Path(sys.argv[1] if len(sys.argv)>1 else Path(__file__).with_name('gcl_nvcuda.c')).read_text(encoding='utf-8')
i=s.index('/* Route large >= 64 KiB pinned UVA H2D')
i=s.index('\n',s.index('if (use_dev_cs) EnterCriticalSection',i))
j=s.index('/* Same-stream, default-stream',i)
code=r'''
#include <stdio.h>
#include <stdlib.h>
typedef int CUresult;
#define CUDA_SUCCESS 0
typedef struct {int d2d_q_cnt,w32_cnt,nbatch,dev_cs;} state;
typedef struct {int dev;} buf;
static int g_cs_init,g_um_cs,logval,fail,unlock_id,submitted;
static void LeaveCriticalSection(int *p){unlock_id=10*unlock_id+*p;}
static int flush(int id,int dev){
    if(dev!=7)abort();
    logval=logval*10+id;
    return fail==id?700+id:0;
}
static int flush_dev_d2d_q(int d){return flush(1,d);}
static int flush_dev_w32_why(int d,int why){if(why!=3)abort();return flush(2,d);}
static int flush_dev_batch(int d){return flush(3,d);}
static int issue(state *dc,buf *b,int use_dev_cs){
''' +s[i:j]+r'''
    submitted++;
    return 0;
}
int main(void){
 int count=0,errors=0;
 for(int lock=0;lock<3;lock++)for(int mask=0;mask<8;mask++)for(fail=0;fail<4;fail++){
    state dc={mask&1,mask&2,mask&4,2};
    buf b={7};
    g_cs_init=lock!=0;g_um_cs=1;
    submitted=unlock_id=logval=0;
    int rc=issue(&dc,&b,lock==2);
    int expected=0,seq=0;
    for(int k=1;k<=3;k++)if(mask&(1<<(k-1))){
        seq=seq*10+k;
        if(fail==k){expected=700+k;break;}
    }
    if(rc!=expected||logval!=seq||submitted!=(expected==0)||unlock_id!=(expected?lock:0))errors++;
    count++;
 }
 printf("cases=%d errors=%d\n",count,errors);
 return errors?1:0;
}'''
with tempfile.TemporaryDirectory() as folder:
    file=Path(folder)/'probe.c'
    file.write_text(code,encoding='utf8')
    exe=Path(folder)/'probe.exe'
    args=['gcc','-std=c11',str(file),'-o',str(exe)] if shutil.which('gcc') else ['cl','/nologo',str(file),'/Fe:'+str(exe)]
    subprocess.run(args,cwd=folder,check=True)
    sys.exit(subprocess.run([str(exe)],cwd=folder).returncode)
