# prof.py <crate under cb2> <out crate>: counts how often each .clone() of the program's own code runs
import re,sys,pathlib
src,dst=map(pathlib.Path,sys.argv[1:]); n=0; tab=[]
for f in sorted((dst/'src').glob('*.rs')):
    L=f.read_text().split('\n'); a=0
    if f.name=='main.rs': a=next(i for i,x in enumerate(L) if x.startswith('fn main()'))
    for i in range(a,len(L)):
        def sub(m):
            global n
            tab.append((f.name,i+1,m.start(),L[i])); n+=1
            return '.clone_c(%d)'%(n-1)
        L[i]=re.sub(r'(?<!::)\.clone\(\)',sub,L[i])
    f.write_text('\n'.join(L))
m=dst/'src/main.rs'; t=m.read_text()
H='''
pub static CLN: [::std::sync::atomic::AtomicU64; %d] = [const { ::std::sync::atomic::AtomicU64::new(0) }; %d];
pub trait CloneC: Clone { #[inline] fn clone_c(&self, k: usize) -> Self { CLN[k].fetch_add(1, ::std::sync::atomic::Ordering::Relaxed); self.clone() } }
impl<T: Clone> CloneC for T {}
pub struct CloneDump; impl Drop for CloneDump { fn drop(&mut self) { for (k, c) in CLN.iter().enumerate() { eprintln!("CLN {k} {}", c.load(::std::sync::atomic::Ordering::Relaxed)); } } }
'''%(n,n)
i=t.index('fn main()'); j=t.index('{\n',i)+2
t=t[:i]+t[i:j]+'let _smelt_clone_dump = CloneDump;\n'+t[j:]
i=t.index('fn main()'); t=t[:i]+H.lstrip()+t[i:]
m.write_text(t)
for f in (dst/'src').glob('*.rs'):
    if f.name!='main.rs':
        L=f.read_text().split('\n'); k=max((i for i,x in enumerate(L[:12]) if x.startswith('#![')),default=-1)+1
        L.insert(k,'use crate::CloneC;'); f.write_text('\n'.join(L))
import json; json.dump(tab,open(str(dst)+'.json','w'))
print(n)
