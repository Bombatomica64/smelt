#!/usr/bin/env python3
"""search.py: is the rule for reading a value in place, instead of copying it, true?

Every small program over a heap of RefCells is run twice: with `x = <read>` a copy, and with x a place read
under a guard. The rule is wrong if it accepts a program whose two runs differ, or whose second run meets a
taken RefCell. It is too strict where it refuses a program that is right for every heap and every callback.

Heap: two lists of two slots, two objects {f: list, g: number}. Locals: l, m lists (one or two), o, p objects
(one or two); o.f and p.f are any of the lists. So every pair of names may or may not be one thing.
"""
import itertools, sys, collections

READS = {'l[0]': ('L', 'l'), 'o.f[0]': ('OL', 'o'), 'o.g': ('O', 'o')}
# statement -> what it writes, as a may-write set over kinds: 'list' cells, 'obj' cells; names it rebinds
STMTS = ['use', 'm[0]=9', 'm[1]=9', 'p.g=9', 'p.f=m', 'l=new', 'o=new', 'm[1]=x', 'p.g=x', 'cb', 'getlen']
CALLBACKS = ['nothing', 'm[0]=9', 'm[1]=9', 'p.g=9', 'p.f=m', 'reads']

class Taken(Exception): pass
class Dangling(Exception): pass

class Heap:
    def __init__(s, l, m, o, p, of, pf):
        s.cell = {'A': [1, 2], 'B': [3, 4], 'P': {'f': of, 'g': 5}, 'Q': {'f': pf, 'g': 6}, 'N': [7, 7], 'R': {'f': 'N', 'g': 8}}
        s.flag = collections.Counter(); s.v = dict(l=l, m=m, o=o, p=p)
    def write(s, c, k, val):
        if s.flag[c]: raise Taken(c)
        s.cell[c][k] = val

def simple(h, st):
    if st == 'm[0]=9': h.write(h.v['m'], 0, 9)
    elif st == 'm[1]=9': h.write(h.v['m'], 1, 9)
    elif st == 'p.g=9': h.write(h.v['p'], 'g', 9)
    elif st == 'p.f=m': h.write(h.v['p'], 'f', h.v['m'])

def run(read, body, loop, heap, cb, view, held):
    """held: how the place form keeps its cells. 'scope': guards to the end of the scope; 'last': to the end of the
    statement that uses x last; 'handle': for o.f[0], a handle to the list is made, only the list stays borrowed."""
    h = Heap(*heap); out = []
    last = max((i for i, s in enumerate(body) if s in ('use', 'm[1]=x', 'p.g=x')), default=-1)
    for _ in range(2 if loop else 1):
        kind, name = READS[read]; c = h.v[name]; guards = []
        if kind == 'OL':
            inner = h.cell[c]['f']
            if view and held != 'handle': guards.append(c)
            c, k = inner, 0
        else: k = 0 if kind == 'L' else 'g'
        if view: guards.append(c); value = lambda: h.cell[c][k]
        else: copy = h.cell[c][k]; value = lambda: copy
        for g in guards: h.flag[g] += 1
        if view and last < 0 and held != 'scope':
            for g in guards: h.flag[g] -= 1
            guards = []
        for i, st in enumerate(body):
            if st == 'use': out.append(value())
            elif st == 'm[1]=x': v = value(); h.write(h.v['m'], 1, v)
            elif st == 'p.g=x': v = value(); h.write(h.v['p'], 'g', v)
            elif st in ('l=new', 'o=new'):
                if guards and st[0] == name and held != 'handle': raise Dangling(st)
                h.v[st[0]] = 'N' if st[0] == 'l' else 'R'
            elif st == 'cb':
                if cb == 'reads': out.append(h.cell[h.v['m']][0])
                else: simple(h, cb)
            elif st == 'getlen': out.append(len(h.cell[h.v['m']]))
            else: simple(h, st)
            if view and i == last and held != 'scope':
                for g in guards: h.flag[g] -= 1
                guards = []
        for g in guards: h.flag[g] -= 1
    out.append(sorted((k, str(v)) for k, v in h.cell.items())); out.append(sorted(h.v.items()))
    return out

HEAPS = list(itertools.product('A', 'AB', 'P', 'PQ', 'AB', 'AB'))
def right(read, body, loop, held, cbs):
    for heap in HEAPS:
        for cb in (cbs if 'cb' in body else ['nothing']):
            try:
                if run(read, body, loop, heap, cb, False, held) != run(read, body, loop, heap, cb, True, held): return ('differs', heap, cb)
            except Taken as t: return ('RefCell taken', heap, cb)
            except Dangling as t: return ('name rebound', heap, cb)
    return None

# --- the candidate rules: does any statement of the range write ...
def writes(st, cbs):
    w = set()
    for s in ([st] if st != 'cb' else cbs):
        if s.startswith('m[0]='): w.add('list.0')
        if s.startswith('m[1]='): w.add('list.1')
        if s.startswith('p.g'): w.add('obj.g')
        if s.startswith('p.f'): w.add('obj.f')
    return w
def reads_cells(read, held): return {'l[0]': {'list'}, 'o.g': {'obj'}, 'o.f[0]': {'list'} if held == 'handle' else {'list', 'obj'}}[read]
def reads_slots(read): return {'l[0]': {'list.0'}, 'o.g': {'obj.g'}, 'o.f[0]': {'list.0', 'obj.f'}}[read]
def rng(body, held, include_last=True):
    if held == 'scope': return body
    last = max((i for i, s in enumerate(body) if s in ('use', 'm[1]=x', 'p.g=x')), default=-1)
    return body[:last + (1 if include_last else 0)] if last >= 0 else []
def rebinds(read, body, held): return held != 'handle' and any(s == f'{READS[read][1]}=new' for s in body)
RULES = {
  # 1. nothing writes the slot itself between the read and the last use
  'slot':  lambda r, b, held, cbs: not any(writes(s, cbs) & reads_slots(r) for s in rng(b, held)) and not rebinds(r, rng(b, held), held),
  # 2. nothing writes the cell, but the statement of the last use is let off ("it reads before it writes")
  'cell-but-last': lambda r, b, held, cbs: not any(w.split('.')[0] in reads_cells(r, held) for s in rng(b, held, False) for w in writes(s, cbs)) and not rebinds(r, rng(b, held), held),
  # 3. nothing writes the innermost cell only (the outer object of o.f[0] is let off)
  'inner': lambda r, b, held, cbs: not any(w.split('.')[0] in ({'obj'} if r == 'o.g' else {'list'}) for s in rng(b, held) for w in writes(s, cbs)) and not rebinds(r, rng(b, held), held),
  # 4. nothing writes any cell of the path, the statement of the last use included
  'cells': lambda r, b, held, cbs: not any(w.split('.')[0] in reads_cells(r, held) for s in rng(b, held) for w in writes(s, cbs)) and not rebinds(r, rng(b, held), held),
}
N = int(sys.argv[1]) if len(sys.argv) > 1 else 3
bodies = [list(b) for n in range(N + 1) for b in itertools.product(STMTS, repeat=n)]
known = [['nothing', 'reads'], ['m[1]=9'], ['p.g=9'], CALLBACKS]   # what is known of the callback
table = {}
for held in ('scope', 'last', 'handle'):
    for name in RULES: table[name, held] = [0, 0, 0, None]
    for read in READS:
        if held == 'handle' and read != 'o.f[0]': continue
        for body in bodies:
            for loop in (False, True):
                for cbs in (known if 'cb' in body else known[:1]):
                    bad = right(read, body, loop, held, cbs)
                    for name, rule in RULES.items():
                        t = table[name, held]; ok = rule(read, body, held, cbs)
                        if ok: t[0] += 1
                        if ok and bad:
                            t[1] += 1
                            if t[3] is None or len(body) < len(t[3][1]): t[3] = (read, body, 'loop' if loop else 'once', cbs if 'cb' in body else '', bad)
                        if not ok and not bad: t[2] += 1
print(f'{len(bodies)} bodies of up to {N} statements, {len(HEAPS)} heaps')
for (name, held), (acc, wrong, strict, ex) in table.items():
    print(f'{name:14} {held:7} accepts {acc:6}  wrong {wrong:5}  refuses though right {strict:5}', ex or '')
