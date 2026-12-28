import re,sys,pathlib,collections
def load(p):
    p=pathlib.Path(p); return '\n'.join(f.read_text(errors='ignore') for f in ([p] if p.is_file() else sorted(p.rglob('*.rs'))))
def stats(text):
    h=set(re.findall(r'struct (\w+)(?:<[^>]*>)?\(::std::rc::Rc<::std::cell::RefCell<\1Inner',text))
    body=text
    recs={m[1]:m[2] for m in re.finditer(r'(?m)^(?:pub(?:\(crate\))? )?struct (\w+)(?:<[^>{]*>)? \{\n((?:    [^\n]*\n)*)\}',text) if not m[1].startswith('Smelt') and not m[1].startswith('Js')}
    fields=[l.strip() for b in recs.values() for l in b.split('\n') if ':' in l]
    fl=lambda r:sum(bool(re.search(r,f)) for f in fields)
    lists=collections.Counter(re.findall(r'SmeltList<(\w+)',body)); vec=len(re.findall(r'(?m)^    let (?:mut )?\w+: Vec<',body)); sl=len(re.findall(r'(?m)^    let (?:mut )?\w+: SmeltList<',body))
    par=len(re.findall(r'(?m)^\s*(?:pub\(crate\) )?(?:async )?fn [^\n]*?\([^\n]*?: SmeltList<',body)); ref=len(re.findall(r'(?m)^\s*(?:pub\(crate\) )?fn [^\n]*?\([^\n]*?: &(?:mut )?SmeltList<',body))
    inlist={r for r in h if lists.get(r)}
    return dict(records=len(recs),shared=len(h),shared_in_list=len(inlist),value_in_list=len({r for r in recs if lists.get(r)}-h),fields=len(fields),f64=fl(r': (Option<)?f64'),strs=fl(r': (Option<)?JsString'),listf=fl(r': (Option<)?SmeltList<'),boolf=fl(r': (Option<)?bool'),let_vec=vec,let_list=sl,fn_list=par,fn_ref_list=ref,lits=len(re.findall(r'JsString::from\("',body)))
tot=None
for a in sys.argv[1:]:
    n,p=a.split('=')
    ps=list(pathlib.Path('.').glob(p)) if '*' in p else [p]
    s=collections.Counter()
    for q in ps: s.update(stats(load(q)))
    print(n,len(ps),dict(s))
