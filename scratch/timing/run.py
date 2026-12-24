import resource,subprocess,sys,os
bins=sys.argv[1:3]; res={}
def cpu(cmd):
    a=resource.getrusage(resource.RUSAGE_CHILDREN); r=subprocess.run(cmd,capture_output=True,text=True)
    b=resource.getrusage(resource.RUSAGE_CHILDREN); assert r.returncode==0,(cmd,r.stderr[-300:])
    return b.ru_utime+b.ru_stime-a.ru_utime-a.ru_stime,r.stdout
for mode in sys.argv[3:]:
    best=[9e9,9e9]; out=[None,None]
    for _ in range(15):
        for i,b in enumerate(bins):
            t,out[i]=cpu([b,mode]); best[i]=min(best[i],t)
    print(mode,'before %.4f after %.4f %+.1f%%'%(best[0],best[1],100*(best[1]/best[0]-1)),'same output' if out[0]==out[1] else 'OUTPUT DIFFERS')
