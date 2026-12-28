"""Exhaustive search: may the records of a list live in the list itself?

JavaScript: lists hold references. Layout: owning lists hold rows; a local is an owned row or a loan (list, index).
Lists L, M own rows; T is a temporary list of loans (`[...L]`, `L.filter(..)`). `alias` makes M another name of L.
A rule keeps for each local/temporary: F (fresh, only name), ('L', list) a loan, X (not usable). The joint state
(rule, JavaScript, layout) is explored breadth first; after each step every usable name and every list must read the same.
Joins of branches only ever lose facts, so every state may also weaken (F or loan to X): this covers every join."""
import sys
from itertools import product
VARIANTS={
 'by_name':      dict(alias=False, store_loan=False, set_kills=True, removal_kills=True, second_name=False, loanlist_kill=True),
 'full':         dict(alias=True,  store_loan=False, set_kills=True, removal_kills=True, second_name=False, loanlist_kill=True),
 'no_set_kill':  dict(alias=True,  store_loan=False, set_kills=False,removal_kills=True, second_name=False, loanlist_kill=True),
 'no_removal_kill':dict(alias=True,store_loan=False, set_kills=True, removal_kills=False,second_name=False, loanlist_kill=True),
 'store_loan':   dict(alias=True,  store_loan=True,  set_kills=True, removal_kills=True, second_name=False, loanlist_kill=True),
 'two_fresh':    dict(alias=True,  store_loan=False, set_kills=True, removal_kills=True, second_name=True,  loanlist_kill=True),
 'temp_survives':dict(alias=True,  store_loan=False, set_kills=True, removal_kills=True, second_name=False, loanlist_kill=False),
}
V=('x','y'); LS=('L','M')
# state: (rule(x,y,T), js(heap tuple, x,y, storage of L and M (index into stores), stores, T), lay(x,y,stores,T))
def start(): return ((('X','X','X')),((),(None,None),(0,1),((),()),None),((None,None),((),()),None))
def rd(lay,v):
    stores=lay[1]
    if v is None: return None
    if v[0]=='own': return v[1]
    s,i=v[1:]; return stores[s][i] if i<len(stores[s]) else 'gone'
def ok(st):
    r,j,l=st; heap,jl,names,js,jt=j
    for k in (0,1):
        if r[k]!='X' and jl[k] is not None:
            if rd(l,l[0][k])!=heap[jl[k]]: return False
    if r[2]!='X' and jt is not None:
        if [heap[o] for o in jt]!=[rd(l,e) for e in l[2]]: return False
    return all([heap[o] for o in js[s]]==list(l[1][s]) for s in set(names))
def put(t,i,v): return t[:i]+(v,)+t[i+1:]
def steps(st,o):
    r,j,l=st; heap,jl,names,js,jt=j; ll,ls,lt=l
    same=lambda a,b: a==b or o['alias'] and names[0]==names[1]   # may the two names be one list? (the rule knows aliases exactly here)
    def kill(r,name):
        q=list(r)
        for k in (0,1):
            if r[k][0]=='L' and same(r[k][1],name): q[k]='X'
        if o['loanlist_kill'] and r[2][0]=='L' and same(r[2][1],name): q[2]='X'
        return tuple(q)
    for k in range(3):
        if r[k]!='X': yield f'weaken {k}',(put(r,k,'X'),j,l)
    for k in (0,1):
        v=V[k]
        if len(heap)<3:
            f=len(heap)*10
            yield f'{v}=new',(put(r,k,'F'),(heap+(f,),put(jl,k,len(heap)),names,js,jt),(put(ll,k,('own',f)),ls,lt))
        if r[k]!='X' and jl[k] is not None:
            nv=heap[jl[k]]+1
            if nv%10<3:
                e=ll[k]
                if e[0]=='own': l2=(put(ll,k,('own',nv)),ls,lt)
                elif rd(l,e)=='gone': l2=None
                else: l2=(ll,put(ls,e[1],put(ls[e[1]],e[2],nv)),lt)
                yield f'{v}.f++',(r,(put(heap,jl[k],nv),jl,names,js,jt),l2 or l)
            w=1-k
            if r[k][0]=='L' or o['second_name']:
                yield f'{V[w]}={v}',(put(r,w,r[k]),(heap,put(jl,w,jl[k]),names,js,jt),(put(ll,w,ll[k]),ls,lt))
            else: yield f'{V[w]}=move {v}',(put(put(r,w,'F'),k,'X'),(heap,put(jl,w,jl[k]),names,js,jt),(put(ll,w,ll[k]),ls,lt))
            if r[k]=='F' or o['store_loan']:
                for n in (0,1):
                    s=names[n]
                    if len(js[s])<3:
                        row=rd(l,ll[k])
                        yield f'{LS[n]}.push({v})',(put(r,k,('L',LS[n])),(heap,jl,names,put(js,s,js[s]+(jl[k],)),jt),(put(ll,k,('loan',s,len(ls[s]))),put(ls,s,ls[s]+(row,)),lt))
                    if js[s]:
                        row=rd(l,ll[k]); r2=kill(r,LS[n]) if o['set_kills'] else r
                        yield f'{LS[n]}[0]={v}',(put(r2,k,('L',LS[n])),(heap,jl,names,put(js,s,put(js[s],0,jl[k])),jt),(put(ll,k,('loan',s,0)),put(ls,s,put(ls[s],0,row)),lt))
        for n in (0,1):
            s=names[n]
            for i in range(min(2,len(js[s]))):
                yield f'{v}={LS[n]}[{i}]',(put(r,k,('L',LS[n])),(heap,put(jl,k,js[s][i]),names,js,jt),(put(ll,k,('loan',s,i)),ls,lt))
            if js[s]:
                r2=kill(r,LS[n]) if o['removal_kills'] else r
                yield f'{v}={LS[n]}.shift()',(put(r2,k,'F'),(heap,put(jl,k,js[s][0]),names,put(js,s,js[s][1:]),jt),(put(ll,k,('own',ls[s][0])),put(ls,s,ls[s][1:]),lt))
        if r[2]!='X' and jt:
            yield f'{v}=T[0]',(put(r,k,r[2]),(heap,put(jl,k,jt[0]),names,js,jt),(put(ll,k,lt[0]),ls,lt))
    for n in (0,1):
        s=names[n]
        if len(js[s])>1:
            r2=kill(r,LS[n]) if o['removal_kills'] else r
            yield f'{LS[n]}.reverse()',(r2,(heap,jl,names,put(js,s,js[s][::-1]),jt),(ll,put(ls,s,ls[s][::-1]),lt))
        yield f'T=[...{LS[n]}].reverse()',(put(r,2,('L',LS[n])),(heap,jl,names,js,js[s][::-1]),(ll,ls,tuple(('loan',s,i) for i in range(len(ls[s])))[::-1]))
    if names==(0,1): yield 'M=L',(kill(r,'M'),(heap,jl,(0,0),js,jt),l)
def search(name,o,depth):
    seen={start():None}; front=[start()]
    for d in range(depth):
        nxt=[]
        for st in front:
            for what,n in steps(st,o):
                if n in seen: continue
                seen[n]=(st,what)
                if not ok(n):
                    path=[]; c=n
                    while seen[c]: path.append(seen[c][1]); c=seen[c][0]
                    return f'{name:16} FALSE after {len(seen)} states: '+'; '.join(path[::-1])
                nxt.append(n)
        front=nxt
    return f'{name:16} holds, {len(seen)} states, depth {depth}'
for n,o in VARIANTS.items(): print(search(n,o,int(sys.argv[1])),flush=True)
