# usage: mk.py <kind> <name> <source dist/src> <dist Cargo.toml> ; kinds: gen (as generated), nocc (cycle collector off)
import re,os,sys,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); kind,name,src,toml=sys.argv[1:5]
d=f'{H}b/m/{kind}-{name}'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(src,d+'/src')
t=open(toml).read(); t=re.sub(r'(?m)^\[workspace\]\n','',t); t=re.sub(r'\[profile\.release\]\n(?:[^\[\n].*\n?)*','',t)
open(d+'/Cargo.toml','w').write(re.sub(r'(?m)^name = .*',f'name = "{kind}-{name}"',t,count=1))
def nocc(s):
    s=re.sub(r'(?m)^impl(<[^>]*>)? Drop for \w+(<[^>]*>)? \{ fn drop\(&mut self\) \{ smelt_cc_release\(&self\.0\); \} \}\n','',s)
    s=re.sub(r'(fn smelt_cc_closure<[^\n]*\{\n)',r'\1    if true { return closure; }\n',s)
    s=re.sub(r'(fn smelt_cc_capture\([^\n]*\{\n)',r'\1    if true { return SmeltCcCaptures(Vec::new()); }\n',s)
    return re.sub(r'(fn smelt_cc_release<[^\n]*\{\n)',r'\1    if true { return; }\n',s)
fs=[os.path.join(r,f) for r,_,g in os.walk(d+'/src') for f in g if f.endswith('.rs')]
for p in fs:
    s=open(p).read()
    if kind=='nocc': s=nocc(s)
    open(p,'w').write(s)
