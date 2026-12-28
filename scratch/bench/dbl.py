# dbl.py <crate> <out crate> <class>: every copy of a class (elem: read out of a field, a cell or an element;
# capt: taken for a closure; name: of a name) is made twice and one dropped, so the program costs what the copies cost
import re,sys,pathlib,shutil,json
src,dst,cl=pathlib.Path(sys.argv[1]),pathlib.Path(sys.argv[2]),sys.argv[3]
shutil.rmtree(dst,ignore_errors=True); shutil.copytree(src/'src',dst/'src')
for f in ('Cargo.toml','Cargo.lock'):
    if (src/f).exists(): shutil.copy(src/f,dst/f)
def back(s,i):
    # start of the postfix chain that ends at i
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
n=0; tab={}
for f in sorted((dst/'src').glob('*.rs')):
    t=f.read_text(); a=t.index('fn main()') if f.name=='main.rs' else 0
    head,b=t[:a],t[a:]; out=[]; at=0
    for m in re.finditer(r'\.clone(d?)\(\)',b):
        i=back(b,m.start()); r=b[i:m.start()]; ln=b[b.rfind('\n',0,m.start())+1:b.find('\n',m.start())]
        if m.group(1): k='elem' if re.search(r'\.(get|borrow|element|first|last|iter|values)\w*\(',r) else 'other'
        elif re.match(r'\s*let (mut )?(\w+) = \2\.clone\(\);',ln) and r==re.match(r'\s*let (mut )?(\w+)',ln).group(2): k='capt'
        elif re.fullmatch(r'\w+',r): k='smelt' if r.startswith('smelt_') else 'name'
        elif re.search(r'\w\[|\w\.\w|\)\.\w',r): k='elem'
        else: k='other'
        tab.setdefault(k,[]).append(r[:80]); 
        if k=='elem': k='path' if re.fullmatch(r'[\w.]+',r) else 'cell'
        if k==cl or cl=='elem' and k in ('path','cell'): out.append(b[at:m.start()]+('.clone2()' if not m.group(1) else '.cloned2()')); at=m.end(); n+=1
    f.write_text(head+''.join(out)+b[at:])
m=dst/'src/main.rs'; t=m.read_text(); i=t.index('fn main()')
H='''pub trait Clone2: Clone { #[inline] fn clone2(&self) -> Self { drop(::std::hint::black_box(self.clone())); self.clone() } }
impl<T: Clone> Clone2 for T {}
pub trait Cloned2 { type Out; fn cloned2(self) -> Self::Out; }
impl<T: Clone> Cloned2 for Option<&T> { type Out = Option<T>; #[inline] fn cloned2(self) -> Option<T> { self.map(Clone2::clone2) } }
impl Cloned2 for Option<SmeltUnknown> { type Out = Self; #[inline] fn cloned2(self) -> Self { self } }
impl<'a, T: Clone> Cloned2 for ::std::slice::Iter<'a, T> { type Out = ::std::iter::Map<Self, fn(&'a T) -> T>; #[inline] fn cloned2(self) -> Self::Out { self.map(Clone2::clone2 as fn(&'a T) -> T) } }
'''
m.write_text(t[:i]+H+t[i:])
for f in (dst/'src').glob('*.rs'):
    if f.name!='main.rs':
        L=f.read_text().split('\n'); k=max((i for i,x in enumerate(L[:12]) if x.startswith('#![')),default=-1)+1
        L.insert(k,'use crate::{Clone2, Cloned2};'); f.write_text('\n'.join(L))
print(cl,n,{k:len(v) for k,v in tab.items()})
json.dump(tab,open(str(dst)+'.json','w'))
