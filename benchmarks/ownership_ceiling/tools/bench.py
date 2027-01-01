# usage: bench.py <rounds> <program> <variant>... : least cycles, instructions of interleaved runs; output must be Node's.
import os,subprocess,sys
H=os.path.expanduser('~/scratch/ownership-ceiling/'); r=int(sys.argv[1]); p=sys.argv[2]; V=sys.argv[3:]
want=open(f'{H}ts/{p}/node.out').read(); best={}
for i in range(r):
    for v in V:
        rd,w=os.pipe(); q=subprocess.Popen(['perf','stat','-x,','-e','cycles:u,instructions:u,cache-misses:u','-o',f'/dev/fd/{w}',f'{H}x/{v}-{p}'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,pass_fds=(w,)); os.close(w)
        o=q.stdout.read().decode(); s=os.fdopen(rd).read(); q.wait()
        if o!=want: print('BAD OUTPUT',v,o[:200]); V=[x for x in V if x!=v]; continue
        n=[float(l.split(',')[0]) for l in s.splitlines() if ':u' in l]; best[v]=[min(a,b) for a,b in zip(best.get(v,[1e18]*3),n)]
b=best[V[0]]
for v in V: c,n,m=best[v]; print(f'{p:7}{v:14}{c/1e6:8.0f} Mcyc {100*(c/b[0]-1):+6.1f}% {n/1e6:8.0f} Minst {100*(n/b[1]-1):+6.1f}% {m/1e6:7.2f} Mmiss')
