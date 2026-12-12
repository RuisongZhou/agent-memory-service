import json,sys,math,re
from pathlib import Path
root=Path(sys.argv[1])
def io(r):
    return int(re.search(r"\nwrite_bytes: (\d+)",r["io"])[1])
def pct(a,p):
    return round(sorted(a)[math.ceil(p*len(a))-1],3)
def report(name):
    d=root/name
    records=[json.loads("{"+x) for x in (d/"perfRun.log").read_text().split(r"\n{")[1:]]
    print(name)
    for r in records:
        a,b=r['before'],r['after']
        print(r['batch'],b['bytes'],b['flush']-a['flush'],b['writes']-a['writes'],round(r['totalNs']/1e6,2),io(b)-io(a),b["pending"])
    tests={}
    for line in (d/"queries.tsv").read_text().splitlines():
        i,ns,r=line.split(r"\t")
        r=json.loads(r)
        if int(i)>=10:tests.setdefault(r['mode'],[]).append((int(ns)/1e6,r))
    for k,t in tests.items():
        print(k,len(t),set((r['hydrate'],r['select']) for _,r in t),[pct([x for x,_ in t],p) for p in [.5,.95,.99]],[pct([r['us']/1000 for _,r in t],p) for p in [.5,.95,.99]])
        print([x['memoryId'] for x in t[0][1]['items']])
    return tests,records
a,r=report('base')
b,s=report('verified')
def ranked(r):
    return [x['memoryId'] for x in r['items']]
assert len(r)==len(s)==3
for k in a:
    assert len(a[k])==len(b[k])==100
    assert all(ranked(t[1])==ranked(v[1]) for t,v in zip(a[k],b[k]))
    print(k,'identical rank lists',100,'identical full records',sum(t[1]['items']==v[1]['items'] for t,v in zip(a[k],b[k])))
for x,y in zip(r,s):
    for k in ['k','v']:
        assert ranked(x[k])==ranked(y[k])
        field='score' if k=='k' else 'distance'
        print(k,field,x[k]['items'][0][field],y[k]['items'][0][field])
for name in ['migrate','rebuild']:
    path=root/(name+'.log')
    if path.exists():
        recovered=[json.loads('{'+x) for x in path.read_text().strip().split(r"\n{")[1:]]
        for i,key in [(1,'k'),(2,'v')]:
            assert recovered[i]['items']==r[-1][key]['items']
        print(name,'identical records including scores')
