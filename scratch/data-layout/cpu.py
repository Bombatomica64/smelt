import os,sys,subprocess
names=sys.argv[2:]; best={n:[] for n in names}
for r in range(int(sys.argv[1])):
    for n in names:
        p=subprocess.Popen([os.path.expanduser('~/scratch/data-layout/exe/')+n],stdout=subprocess.DEVNULL)
        _,_,u=os.wait4(p.pid,0); best[n].append((u.ru_utime+u.ru_stime)*1000)
b=min(best[names[0]])
for n in names: l=sorted(best[n]); print(f'{n:22} min {l[0]:8.2f} ms  median {l[len(l)//2]:8.2f}  ratio {l[0]/b:.3f}')
