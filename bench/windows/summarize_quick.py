import gzip,json,sys
rows=[json.loads(l) for l in gzip.open(sys.argv[1],'rt')]
r0,r1=rows[2],rows[-1]; dt=r1['t']-r0['t']; print(len(rows),dt)
for k,v in sorted(r1['g'].items(), key=lambda kv:-kv[1]['cpu'])[:10]:
    d=(v['cpu']-r0['g'].get(k,{'cpu':0})['cpu'])/100/dt
    print(f"{k:24s} cores={d:.4f} n={v['n']} rss={v['rss']//1024}MB pss={v['pss']//1024}MB")
print('cg cores',(r1['cg']['cpu_us']-r0['cg']['cpu_us'])/1e6/dt)
