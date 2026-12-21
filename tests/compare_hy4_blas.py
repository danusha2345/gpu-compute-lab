"""Compare ordered Strata cuBLAS and cuBLASLt calls. Addresses and timestamps vary by run.
Reports observable dispatch, not equality of data or kernel code. Requires Python 3.9+.
"""
import argparse
import csv
from pathlib import Path
import re
from itertools import zip_longest

def parse(folder):
    api, lt = [], []
    for block in (folder/'blas.log').read_text().split('I! cuBLAS ')[1:]:
        fn = re.search(r'__cdecl (cublas\w+)\(',block)
        if not fn or 'Gemm' not in fn[1]:
            continue
        vals = re.findall(r'^i!  (\w+): type=.*?; val=(.*)$',block,re.M)
        gpu = re.search(r' GPU=(\d+);',block)
        if not gpu or not {'m','n','k','computeType','algo'} <= dict(vals).keys():
            raise ValueError(f'Incomplete GEMM record in {folder} at {len(api)+1}')
        params = ' '.join(f'{k}={v}' for k,v in vals if not v.startswith('POINTER'))
        api.append((fn[1]+' '+params,'GPU='+gpu[1]))
    for line in (folder/'lt.log').read_text().splitlines():
        if '[Trace][cublasLtHSSMatmul]' not in line:
            continue
        body = line.split('[Trace][cublasLtHSSMatmul]')[1]
        clean = re.sub(r'\b(?:[ABCD]|workSpace|stream)=0[xX][a-fA-F0-9]+\s*','',body).strip()
        desc,sep,algo = clean.partition(' algo=')
        if not sep or 'workSpaceSizeInBytes=' not in algo or 'computeDesc=' not in desc:
            raise ValueError(f'Incomplete Lt record in {folder} at {len(lt)+1}')
        lt.append((desc,algo))
    if not api or not lt:
        raise ValueError(f'Missing cuBLAS or cuBLASLt records in {folder}')
    return api,lt

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference',type=Path)
    parser.add_argument('actual',type=Path)
    parser.add_argument('output',type=Path)
    args = parser.parse_args()
    a,b = parse(args.reference),parse(args.actual)
    failed = False
    with args.output.open('x',newline='') as f:
        writer=csv.writer(f)
        writer.writerow(['kind','ordinal','same_parameters','same_dispatch','reference_params','actual_params','reference_dispatch','actual_dispatch'])
        for name,x,y in zip(('GEMM','Lt'),a,b):
            params,dispatch = [],[]
            for i,(l,r) in enumerate(zip_longest(x,y,fillvalue=('','')),1):
                if l[0]!=r[0]: params.append(i)
                if l[1]!=r[1]: dispatch.append(i)
                writer.writerow([name,i,int(l[0]==r[0]),int(l[1]==r[1]),l[0],r[0],l[1],r[1]])
            print(name,len(x),len(y),'parameters differing',len(params),params[:5],'dispatch differing',len(dispatch),dispatch[:5])
            failed |= bool(params or dispatch)
    return int(failed)

if __name__=='__main__':
    raise SystemExit(main())
