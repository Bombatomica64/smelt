"""census.py <base> <out>: counts lists (and their length when made), strings and shared records a program allocates."""
import re, shutil, pathlib, sys
b,o=map(pathlib.Path,sys.argv[1:3]); shutil.rmtree(o,ignore_errors=True); shutil.copytree(b,o); m=o/'src/main.rs'; t=m.read_text()
t=t.replace("fn new(values: Vec<T>) -> Self { Self { id: smelt_next_object_id()","fn new(values: Vec<T>) -> Self { census_list(values.len()); Self { id: smelt_next_object_id()",1)
t=t.replace("fn with_id(id: usize, values: Vec<T>) -> Self { Self {","fn with_id(id: usize, values: Vec<T>) -> Self { census_list(values.len()); Self {",1)
t=t.replace("Self(::std::rc::Rc::new(units.to_vec()))","{ census(0, units.len()); Self(::std::rc::Rc::new(units.to_vec())) }",1)
t=t.replace("Self(::std::rc::Rc::new(units))","{ census(0, units.len()); Self(::std::rc::Rc::new(units)) }",1)
t+='''
thread_local! { static CENSUS: Census = const { Census([const { ::std::cell::Cell::new(0) }; 40]) }; }
struct Census([::std::cell::Cell<u64>; 40]);
impl Drop for Census { fn drop(&mut self) { eprintln!("strings {} empty {} | lists {} by length 0..8,9+: {:?} | records {}", self.0[0].get(), self.0[1].get(), self.0[10].get(), (11..21).map(|i| self.0[i].get()).collect::<Vec<_>>(), self.0[30].get()); } }
fn hit(i: usize) { let _ = CENSUS.try_with(|c| c.0[i].set(c.0[i].get() + 1)); }
fn census(i: usize, n: usize) { hit(i); if n == 0 { hit(i + 1); } }
fn census_list(n: usize) { hit(10); hit(11 + n.min(9)); }
pub fn census_record<T>(v: T) -> T { hit(30); v }
'''
m.write_text(t)
