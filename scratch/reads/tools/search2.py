#!/usr/bin/env python3
"""search2.py [size] [jobs]: the rule for reading in place, over programs with control flow.

A program is a tree of statements (if, loop, try/catch) turned into a graph. Every branch, every number of
rounds (0 to 2) and every throw of a callback is tried, from every heap. The value x is read once per visit of
its `read`; in the place form x is a borrow whose guards are held exactly where x is live: they are dropped on
the edge, the one of a throw included, into a node from which x cannot be used any more.
"""
import itertools, sys, collections, multiprocessing
ALPHA = {
 'l[0]':   ['use', 'm[0]=9', 'm[1]=x', 'root=new', 'cb:pure', 'cb:list', 'cb:root', 'await', 'throw'],
 'o.g':    ['use', 'p.g=9', 'p.g=x', 'root=new', 'cb:pure', 'cb:obj', 'cb:root', 'await', 'throw'],
 'o.f[0]': ['use', 'm[0]=9', 'p.g=9', 'p.f=m', 'm[1]=x', 'root=new', 'cb:pure', 'cb:list', 'cb:obj', 'cb:root', 'await', 'throw'],
}
USES = {'use', 'm[1]=x', 'p.g=x'}
WRITES = {'m[0]=9': 'list', 'm[1]=x': 'list', 'p.g=9': 'obj', 'p.g=x': 'obj', 'p.f=m': 'obj', 'cb:list': 'list', 'cb:obj': 'obj'}
AWAIT = [None, 'm[0]=9', 'p.g=9', 'root=new']            # what other code may do while this one waits
REBINDS = {'root=new', 'cb:root'}
HEAPS = {'l[0]': [(a, 'P', 'A', 'A') for a in 'AB'], 'o.g': [('A', o, 'A', 'A') for o in 'PQ'],
         'o.f[0]': list(itertools.product('AB', 'PQ', 'AB', 'AB'))}   # m, p, o.f, p.f ; l = A, o = P

def blocks(size, atoms, has_read):
    """All statement lists of exactly `size`, holding the read exactly once if has_read, never otherwise."""
    if size == 0:
        if not has_read: yield ()
        return
    for first in range(1, size + 1):
        for r in ((True, False), (False, True)) if has_read else ((False, False),):
            for s in stmts(first, atoms, r[0]):
                for rest in blocks(size - first, atoms, r[1]): yield (s,) + rest
def stmts(size, atoms, has_read):
    if size == 1:
        if has_read: yield 'read'
        else: yield from atoms
        return
    for b in blocks(size - 1, atoms, has_read): yield ('loop', b)
    for left in range(0, size):
        for r in ((True, False), (False, True)) if has_read else ((False, False),):
            for a in blocks(left, atoms, r[0]):
                for b in blocks(size - 1 - left, atoms, r[1]):
                    if a and left: yield ('if', a, b); yield ('try', a, b)
                    # an empty first arm of an `if` is its mirror image

EXIT = 0
class Graph:
    def __init__(g, body):
        g.op = ['exit']; g.next = [()]; g.exc = [None]
        g.entry = g.block(body, EXIT, EXIT); g.live()
    def add(g, op, nxt, exc=None): g.op.append(op); g.next.append(nxt); g.exc.append(exc); return len(g.op) - 1
    def block(g, body, after, handler):
        for s in reversed(body):
            if isinstance(s, str):
                if s == 'throw': after = g.add(s, (), handler)
                else: after = g.add(s, (after,), handler if s.startswith('cb') or s == 'await' else None)
            elif s[0] == 'loop':
                head = g.add('head', ()); g.next[head] = (g.block(s[1], head, handler), after); after = head
            elif s[0] == 'if': after = g.add('if', (g.block(s[1], after, handler), g.block(s[2], after, handler)))
            else: after = g.block(s[1], after, g.block(s[2], after, handler))
        return after
    def live(g, exc=True):
        n = len(g.op); live = [False] * n; again = True
        while again:
            again = False
            for i in range(n):
                out = any(live[j] for j in g.next[i]) or exc and g.exc[i] is not None and live[g.exc[i]]
                new = g.op[i] in USES or out and g.op[i] != 'read'
                if new != live[i]: live[i] = new; again = True
        g.livein = live
        met, todo = set(), [g.entry]
        while todo:
            i = todo.pop()
            if i not in met: met.add(i); todo += list(g.next[i]) + ([g.exc[i]] if g.exc[i] is not None else [])
        seen, todo = set(), [j for i in met if g.op[i] == 'read' for j in g.next[i]]   # where x holds a value
        while todo:
            i = todo.pop()
            if i in seen: continue
            seen.add(i)
            if g.op[i] != 'read': todo += list(g.next[i]) + ([g.exc[i]] if g.exc[i] is not None else [])
        return [i for i in range(n) if live[i] and i in seen]

class Bad(Exception): pass
def run(g, read, heap, view, handle, choices):
    """One run; `choices` is a list extended on demand. Answers what the program shows."""
    m, p, of, pf = heap; at = 0
    def choose(k):
        nonlocal at
        if at == len(choices): choices.append([0, k])
        at += 1; return choices[at - 1][0]
    cell = {'A': [1, 2], 'B': [3, 4], 'P': {'f': of, 'g': 5}, 'Q': {'f': pf, 'g': 6}, 'N': [7, 7], 'R': {'f': 'N', 'g': 8}}
    root = 'A' if read == 'l[0]' else 'P'; flag = collections.Counter(); x = None; guards = []; out = []; visits = collections.Counter()
    def write(c, k, v):
        if flag[c]: raise Bad('RefCell taken')
        cell[c][k] = v
    def drop():
        nonlocal guards
        for c in guards: flag[c] -= 1
        guards = []
    def effect(op):
        nonlocal root
        if op in ('m[0]=9', 'cb:list'): write(m, 0, 9)
        elif op in ('p.g=9', 'cb:obj'): write(p, 'g', 9)
        elif op == 'p.f=m': write(p, 'f', m)
        elif op in REBINDS:
            if guards and not handle: raise Bad('name rebound')
            root = 'N' if read == 'l[0]' else 'R'
    value = lambda: None if x is None else cell[x[0]][x[1]] if view else x
    i = g.entry
    while i != EXIT:
        op = g.op[i]; nxt = g.next[i][0] if g.next[i] else None
        if op == 'read':
            drop(); path = []; c = root
            if read == 'o.f[0]':
                if not handle: path.append(c)
                c = cell[c]['f']
            k = 'g' if read == 'o.g' else 0; path.append(c); x = (c, k) if view else cell[c][k]
            if view:
                guards = path
                for q in path: flag[q] += 1
        elif op == 'use': out.append(value())
        elif op == 'm[1]=x': write(m, 1, value())
        elif op == 'p.g=x': write(p, 'g', value())
        elif op == 'if': nxt = g.next[i][choose(2)]
        elif op == 'head':
            visits[i] += 1; nxt = g.next[i][1] if visits[i] > 2 else g.next[i][choose(2)]
        elif op == 'throw': nxt = g.exc[i]
        elif op == 'await':
            effect(AWAIT[choose(len(AWAIT))])
            if choose(2): nxt = g.exc[i]
        else:
            effect(op)
            if op.startswith('cb') and choose(2): nxt = g.exc[i]
        if guards and not g.livein[nxt]: drop()
        i = nxt
    return out, str(sorted(cell.items(), key=lambda e: e[0])), root
def broken(g, read, handle):
    for heap in HEAPS[read]:
        choices = []
        while True:
            want = run(g, read, heap, False, handle, choices)
            try:
                if run(g, read, heap, True, handle, choices) != want: return 'differs'
            except Bad as b: return str(b)
            while choices and choices[-1][0] + 1 == choices[-1][1]: choices.pop()
            if not choices: break
            choices[-1][0] += 1
    return None

def cells(read, handle): return {'l[0]': {'list'}, 'o.g': {'obj'}, 'o.f[0]': {'list'} if handle else {'list', 'obj'}}[read]
def rules(g, read, handle):
    at = g.live(); mine = cells(read, handle)
    writes = [i for i in at if WRITES.get(g.op[i]) in mine]; waits = [i for i in at if g.op[i] == 'await']
    rebinds = [] if handle else [i for i in at if g.op[i] in REBINDS]
    full = not (writes or waits or rebinds)
    plain = g.live(exc=False); g.live()
    return {'full': full,
      'a captured rebind let off': not (writes or waits or [i for i in rebinds if g.op[i] == 'root=new']),
      'await let off': not (writes or rebinds),
      'the edge of a throw let off': not any(WRITES.get(g.op[i]) in mine or g.op[i] == 'await' or not handle and g.op[i] in REBINDS for i in plain)}
def job(args):
    read, size, part, parts = args; t = collections.defaultdict(lambda: [0, 0, 0, None])
    for n, body in enumerate(blocks(size, ALPHA[read], True)):
        if n % parts != part: continue
        g = Graph(body)
        if not g.live(): continue                       # x is never used after it is read
        for handle in ((False, True) if read == 'o.f[0]' else (False,)):
            bad = broken(g, read, handle)
            for name, ok in rules(g, read, handle).items():
                r = t[name]
                if ok: r[0] += 1
                if ok and bad: r[1] += 1; r[3] = r[3] or (read, handle, body, bad)
                if not ok and not bad: r[2] += 1; 
                if name == 'full' and not ok and not bad: t['STRICT'][3] = t['STRICT'][3] or (read, handle, body)
    return dict(t)
if __name__ == '__main__':
    N = int(sys.argv[1]) if len(sys.argv) > 1 else 4; jobs = int(sys.argv[2]) if len(sys.argv) > 2 else 4
    total = {}
    with multiprocessing.Pool(jobs) as pool:
        for t in pool.imap_unordered(job, [(r, s, p, 8) for r in ALPHA for s in range(2, N + 1) for p in range(8)]):
            for k, v in t.items():
                w = total.setdefault(k, [0, 0, 0, None])
                for i in range(3): w[i] += v[i]
                if v[3] and (w[3] is None or len(str(v[3])) < len(str(w[3]))): w[3] = v[3]
    print('size up to', N)
    for k, (acc, wrong, strict, ex) in total.items(): print(f'{k:32} accepts {acc:7}  wrong {wrong:6}  refuses though right {strict:6} ', ex or '')
