# cls.py <lib>: how often the copies of each class ran (k/o/cnt-<lib>.txt, k/ccj/<lib>.json), by class; the most run ones
import json,re,sys
l=sys.argv[1]; R='/home/lorenzo/scratch/rand/k/'
tab=json.load(open(R+'ccj/'+l+'.json')); cnt={int(a):int(b) for a,b in re.findall(r'COUNT (\d+) (\d+)',open(R+'o/cnt-'+l+'.txt').read())}
def back(s,i):
    d=0
    while i>0:
        c=s[i-1]
        if c in ')]': d+=1
        elif c in '([':
            if d==0: break
            d-=1
        elif d==0 and not (c.isalnum() or c in '_.?:'): break
        i-=1
    return i
T={}
for k,(f,n,at,line) in enumerate(tab):
    r=line[back(line,at):at]; m=re.match(r'\s*let (mut )?(\w+) = \2\.clone\(\);',line)
    c='closure' if m and r==m.group(2) else ('runtime name' if r.startswith('smelt_') else 'name') if re.fullmatch(r'\w+',r) else ('field of a variable' if re.fullmatch(r'[\w.]+',r) else 'behind a shared handle' if re.search(r'borrow\(|smelt_read|\.get\w*\(|element|self\.0',r) else 'field of a result') if re.search(r'\w\[|\w\.\w|\)\.\w',r) else 'other'
    T.setdefault(c,[]).append((cnt.get(k,0),f,n,r[-90:]))
for c,v in sorted(T.items()):
    v.sort(reverse=True); print(f'{c}: {len(v)} places, {sum(x[0]>0 for x in v)} run, {sum(x[0] for x in v):,} times')
    if len(sys.argv)>2:
        for x in v[:int(sys.argv[2])]: print('    ',*x)
