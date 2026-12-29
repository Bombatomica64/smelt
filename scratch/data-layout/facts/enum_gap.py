"""May a literal union be an enum? Exhaustive over programs of up to N steps.
Places: s: Status (local), t: string (local), r: {status: Status} (object), w: {status: string}, u: unknown; w and u may name r's object.
The enum is wrong as soon as r's object or s holds a text outside the union ('?').
xs: Status[]; a write past its end fills the gap with the default text, which is outside the union."""
from itertools import product
OPS={
 's=lit':   lambda e:e.update(s='a'),
 's=r':     lambda e:e.update(s=e['obj'][e['r']]),
 't=s':     lambda e:e.update(t=e['s']),
 't=other': lambda e:e.update(t='?'),
 'r.set(s)':lambda e:e['obj'].__setitem__(e['r'],e['s']),
 'w=r':     lambda e:e.update(w=e['r']),
 'w={t}':   lambda e:(e['obj'].append(e['t']),e.update(w=len(e['obj'])-1)),
 'w.set(t)':lambda e:e['obj'].__setitem__(e['w'],e['t']),
 's=t as Status':  lambda e:e.update(s=e['t']),
 'r=w as Rec':     lambda e:e.update(r=e['w']),
 'u=r':     lambda e:e.update(u=e['r']),
 'u.set(t)':lambda e:e['obj'].__setitem__(e['u'],e['t']),
 'xs.push(s)':       lambda e:e['xs'].append(e['s']),
 'xs[len+1]=s':      lambda e:e['xs'].extend(['?',e['s']]),
 's=xs[last-1]':     lambda e:e.update(s=e['xs'][-2]),
}
def bad(p):
    e=dict(s='a',t='a',r=0,w=1,u=1,obj=['a','a'],xs=['a','a'])
    for o in p:
        OPS[o](e)
        if e['s']=='?' or e['obj'][e['r']]=='?' or '?' in e['xs']: return True
    return False
casts={'s=t as Status','r=w as Rec'}
RULES={
 'no casts':                         lambda p:not casts&set(p),
 'no casts, nothing erased is written':lambda p:not casts&set(p) and 'u.set(t)' not in p,
 '... and no write at a wider type': lambda p:not casts&set(p) and not('u=r' in p and 'u.set(t)' in p) and not('w=r' in p and 'w.set(t)' in p),
}
RULES['... and no gap is filled']=lambda p,r=list(RULES.values())[-1]:r(p) and 'xs[len+1]=s' not in p
N=5
for name,rule in RULES.items():
    n=0; hit=None
    for k in range(1,N+1):
        for p in product(OPS,repeat=k):
            if rule(p):
                n+=1
                if bad(p): hit=p; break
        if hit: break
    print(f'{name:40}', 'FALSE: '+'; '.join(hit) if hit else f'holds for {n} programs')
