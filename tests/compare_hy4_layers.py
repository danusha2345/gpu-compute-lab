"""Compare two complete Strata Hy4 --dump --all-logits prefill folders.
Use without --gen: generation overwrites the intermediate dumps.
Exit 0 for byte equality, 1 for differences, 2 for invalid data.
Requires NumPy. Writes CSV summaries in a new directory.
"""
from pathlib import Path
import hashlib, csv, argparse
import numpy as np
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("reference",type=Path)
parser.add_argument("actual",type=Path)
parser.add_argument("output",type=Path)
args=parser.parse_args()
folders=[args.reference,args.actual]
root=args.output
def stages():
    for layer in range(42):
        if layer in (1,11,21,31):
            yield f'x_L{layer}_engram'
        for stage in ['attn','mlp']:
            yield f'x_L{layer}_{stage}'
    yield 'logits'
def sha(f):return hashlib.sha256(f.read_bytes()).hexdigest()
def compare():
    if folders[0].resolve()==folders[1].resolve():
        raise ValueError("two different input directories required")
    inputs=[list(map(int,(d/'ids.txt').read_text().split())) for d in folders]
    n=len(inputs[0])
    if not n or inputs[0]!=inputs[1] or any(t<0 or t>=120832 for t in inputs[0]):
        raise ValueError("empty, invalid or mismatched input")
    for d in folders:
        missing=set(stages())-{f.stem for f in d.glob('*.npy')}
        if missing: raise ValueError(f"{d}: missing {sorted(missing)}")
    root.mkdir()
    different=[]
    with (root/'layers.csv').open('w',newline='') as f:
        w=csv.writer(f)
        w.writerow(['stage','values','changed','tokens','first_token','first_changed_feature','NV_first','GCL_first','mean_abs','max_abs','rmse','nv_sha','gcl_sha'])
        for stage in stages():
            files=[d/(stage+'.npy') for d in folders]
            a,b=[np.load(f,allow_pickle=False,mmap_mode='r') for f in files]
            expected=(n,120832) if stage=='logits' else (n,4,3072)
            if a.shape!=expected or b.shape!=expected:
                raise ValueError(f"{stage}: expected {expected}, got {a.shape}, {b.shape}")
            if a.dtype!=np.float32 or b.dtype!=np.float32 or not np.isfinite(a).all() or not np.isfinite(b).all():
                raise ValueError(f"{stage}: expected finite FP32")
            hashes=list(map(sha,files))
            if hashes[0]!=hashes[1]:different.append(stage)
            delta=np.abs(a.astype(np.float64)-b)
            count=np.count_nonzero(delta)
            mask=delta.reshape(n,-1).max(1)>0
            first=['']*4
            if count:
                t=mask.argmax()
                j=(delta[t].reshape(-1)!=0).argmax()
                first=[t+1,j,float(a[t].reshape(-1)[j]),float(b[t].reshape(-1)[j])]
            w.writerow([stage,a.size,count,mask.sum(),*first,delta.mean(),delta.max(),np.sqrt(np.mean(delta**2)),*hashes])
            if stage=='logits':
                with (root/'logits.csv').open('w',newline='') as o:
                    out=csv.writer(o)
                    out.writerow(['position','NV_top1','GCL_top1','NV_logit1','GCL_logit1','NV_logit100','GCL_logit100','NV_100_minus_1','GCL_100_minus_1','max_abs'])
                    for i,(x,y) in enumerate(zip(a,b)):
                        out.writerow([i+1,x.argmax(),y.argmax(),x[1],y[1],x[100],y[100],x[100]-x[1],y[100]-y[1],delta[i].max()])
                print('TOP1',np.count_nonzero(a.argmax(1)==b.argmax(1)),len(a))
    print('Files differing',len(different),'first',next(iter(different),None))
    return int(bool(different))
try:
    raise SystemExit(compare())
except (ValueError,OSError,EOFError) as err:
    parser.error(str(err))

