# split.py <program> <variant>... : user cycles by cause, in millions: the shares of 5 runs, times the least cycles in bench3.log. Each sample goes to the first cause that matches in its chain of inlined functions, innermost first.
import collections,os,re,subprocess,sys
H=os.path.expanduser('~/scratch/ownership-ceiling/'); p=sys.argv[1]; V=sys.argv[2:]
C=[('collector',r'smelt_cc|SmeltCc'),
('reference counts',r'RcInnerPtr|rc::Rc<.*(Clone|Drop)|rc::Rc<[^ ]*>::(inc|dec|drop)|inc_strong|dec_strong|RcInner|is_dangling'),
('borrow flags',r'BorrowRef|RefCell<.*>::(try_)?borrow|cell::Ref<.*(Drop|Clone)|is_reading|is_writing'),
('erased values',r'SmeltUnknown|SmeltObject|SmeltRecord<|SmeltRecord::|SmeltFieldStore|SmeltStoreCell|smelt_decode|smelt_erased|SmeltArray|SmeltLive|smelt_get_unknown|smelt_json_parse|SmeltJsonReader|FromUnknown|smelt_take_object'),
('JSON text',r'smelt_json|serde_json|serde'),
('number text',r'ryu|smelt_number_to_string|Display.*for (i|u)\d|fmt::num|fmt_u64|_fmt_inner|pretty::'),
('number rules',r'smelt_number_|trunc|fract|ceil|floor|smelt_is_number_hole|rem_euclid|fmod|smelt_js_round'),
('hash tables',r'SmeltJsMap|SmeltJsSet|SlotIndex|SmeltMapIndex|SmeltKey|key_hash|smelt_js_hash|SmeltFieldHasher|hashbrown|Hasher|hash::|HashMap|HashSet|SmeltSlots|OwnMap|indexmap|same_key'),
('text',r'JsString|JsStr|smelt_switch_text|String|str::|<str|u16|encode_utf|fmt::|StrSearcher|memchr'),
('lists',r'SmeltList|vec::|Vec<|slice::|raw_vec|RawVec|sort|VecDeque|binary_heap|BinaryHeap')]
R=[(n,re.compile(x)) for n,x in C]; T={}
for v in V:
    b=f'{H}x/{v}-{p}'; d=f'{H}perf-split.data'
    lib=collections.Counter(); own=collections.Counter()
    for turn in range(5):
     subprocess.run(['setarch','-R','perf','record','-q','-e','cycles:u','-F','4999','-o',d,b],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
     o=subprocess.run(['perf','script','-i',d,'--show-mmap-events','-F','period,ip,sym,dso'],capture_output=True,text=True).stdout
     for l in o.splitlines():
        m=re.search(r'\[0x([0-9a-f]+)\(0x[0-9a-f]+\) @ (0x[0-9a-f]+|0) .*libc\.so',l)
        if m and 'r-xp' in l: start=int(m[1],16)-int(m[2],16)
        m=re.match(r'\s*(\d+)\s+([0-9a-f]+)\s+(.*)\s\((.*)\)$',l)
        if not m: continue
        n,ip,sym,dso=int(m[1]),int(m[2],16),m[3],m[4]
        if dso.endswith(f'{v}-{p}'): own[ip]+=n
        elif 'libc' in dso and ip-start>0x150000 or re.search(r'mem(cpy|move|set|cmp)|bcmp',sym): lib['copying memory']+=n
        elif 'libc' in dso: lib['malloc and free']+=n
        else: lib['rest of the system']+=n
    base=0x555555554000; ips=sorted(own); a='\n'.join(hex(i-base) for i in ips)
    o=subprocess.run(['addr2line','-a','-f','-i','-C','-e',b],input=a,capture_output=True,text=True).stdout
    chains=re.split(r'(?m)^0x[0-9a-f]+\n',o)[1:]; assert len(chains)==len(ips),(len(chains),len(ips))
    for ip,ch in zip(ips,chains):
        f=[x for x in ch.splitlines()[::2]]
        for name in f:
            k=next((n for n,r in R if r.search(name)),None)
            if k: break
        lib[k or 'the program itself']+=own[ip]
    B=next(float(l.split()[2]) for l in reversed(open(H+'bench3.log').read().splitlines()) if l.split()[:2]==[p,v]); z=B*1e6/sum(lib.values()); T[v]=collections.Counter({k:n*z for k,n in lib.items()})
keys=sorted({k for t in T.values() for k in t},key=lambda k:-T[V[0]][k])
print(f'{p:20}'+''.join(f'{v:>8}' for v in V))
for k in keys: print(f'{k:20}'+''.join(f'{T[v][k]/1e6:8.0f}' for v in V))
print(f'{"sum":20}'+''.join(f'{sum(T[v].values())/1e6:8.0f}' for v in V))
