import resource,subprocess,sys
cut=sys.argv.index('--'); bins=sys.argv[1:cut]
def cpu(cmd):
    a=resource.getrusage(resource.RUSAGE_CHILDREN); r=subprocess.run(cmd,capture_output=True,text=True)
    b=resource.getrusage(resource.RUSAGE_CHILDREN); assert r.returncode==0,(cmd,r.stderr[-300:])
    return b.ru_utime+b.ru_stime-a.ru_utime-a.ru_stime,r.stdout
for mode in sys.argv[cut+1:]:
    best=[9e9]*len(bins); out=[None]*len(bins)
    for _ in range(15):
        for i,b in enumerate(bins):
            t,out[i]=cpu([b,mode]); best[i]=min(best[i],t)
    print('RESULT',mode,' '.join('%.4f'%t for t in best),'%+.1f%%'%(100*(best[-1]/best[-2]-1)),out)
