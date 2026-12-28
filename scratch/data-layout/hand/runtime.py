"""runtime.py <base> <out> <lit|ecow|litecow>: runtime-wide string variants of any generated crate."""
import re, shutil, pathlib, sys
b,o,what=pathlib.Path(sys.argv[1]),pathlib.Path(sys.argv[2]),sys.argv[3]
shutil.rmtree(o,ignore_errors=True); shutil.copytree(b,o); m=o/'src/main.rs'
if 'lit' in what:
    n=0
    for f in (o/'src').glob('*.rs'):
        t,k=re.subn(r'JsString::from\(("(?:[^"\\]|\\.)*")\)', r'smelt_lit!(\1)', f.read_text()); n+=k; f.write_text(t)
    t=m.read_text(); mac='macro_rules! smelt_lit { ($s:literal) => {{ thread_local! { static L: JsString = <JsString as From<&str>>::from($s); } L.with(Clone::clone) }}; }\n'
    i=t.index('\n', t.rindex('#![', 0, 3000))+1; m.write_text(t[:i]+mac+t[i:]); print(o.name, n, 'literals')
if 'ecow' in what:
    t=m.read_text()
    for a,c in [('pub struct JsString(::std::rc::Rc<Vec<u16>>);','pub struct JsString(::ecow::EcoVec<u16>);'),
      ('Self(::std::rc::Rc::new(units.to_vec()))','Self(::ecow::EcoVec::from(units))'),
      ('::std::rc::Rc::make_mut(&mut self.0).extend_from_slice(other.0);','self.0.extend_from_slice(other.0);'),
      ('::std::rc::Rc::make_mut(&mut self.0).push(unit);','self.0.push(unit);'),
      ('Self(::std::rc::Rc::new(units))','Self(::ecow::EcoVec::from(units))'),
      ('return Self::from(text.bytes().map(u16::from).collect::<Vec<_>>());','return Self(text.bytes().map(u16::from).collect());')]:
        assert t.count(a)>=1,(a,t.count(a)); t=t.replace(a,c)
    m.write_text(t); c=o/'Cargo.toml'; c.write_text(c.read_text().replace('[dependencies]\n','[dependencies]\necow = "0.2"\n',1))
