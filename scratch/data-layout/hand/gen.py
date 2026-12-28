"""gen.py: one crate per layout. (string kinds|enum) x (handle|inline|soa) x (f64|int) x (all fields|dead dropped)"""
import re, shutil, pathlib, os
root=pathlib.Path(os.path.expanduser('~/scratch/data-layout')); hand=(root/'hand/hand.rs').read_text()
F=['id','supplier_id','unit_cents','on_hand','on_order','reorder_point','reorder_quantity','sold_today','sold_total','last_sale_day']
def store(kind, layout, num, dead):
    s='#![allow(dead_code, unused_variables)]\nuse super::*;\n'
    s+={'f64':'pub type N = f64;\npub type C = f64;\n','int':'pub type N = i32;\npub type C = i64;\n'}[num]
    if kind=='str':
        s+='pub type Z = JsString; pub type K = JsString;\n'
        s+='pub fn sale() -> K { JsString::from("sale") } pub fn loss() -> K { JsString::from("loss") } pub fn receipt() -> K { JsString::from("receipt") }\n'
        s+='pub fn zone_at(i: f64) -> Z { SMELT_GLOBAL_SMELT_IDENTITY__ZONES_0.with(|z| z.borrow().borrow()[i as usize].clone()) } pub fn zone_name(z: &Z) -> String { z.to_string_lossy() }\n'
    else:
        s+='#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Z { Cold, Dry, Bulk, Yard }\n#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum K { Sale, Receipt, Loss }\n'
        s+='pub fn sale() -> K { K::Sale } pub fn loss() -> K { K::Loss } pub fn receipt() -> K { K::Receipt }\n'
        s+='pub fn zone_at(i: f64) -> Z { [Z::Cold, Z::Dry, Z::Bulk, Z::Yard][i as usize] } pub fn zone_name(z: &Z) -> &\'static str { match z { Z::Cold => "cold", Z::Dry => "dry", Z::Bulk => "bulk", Z::Yard => "yard" } }\n'
    s+='pub struct ItemRow { pub sku: JsString, pub name: JsString, pub zone: Z, '+', '.join(f'pub {f}: N' for f in F)+' }\n'
    mf=[('kind','K'),('quantity','N'),('cents','C')]+([] if dead else [('day','N'),('item','N')])
    s+='#[derive(Clone)] pub struct MoveRow { '+', '.join(f'pub {a}: {b}' for a,b in mf)+' }\n'
    s+='impl MoveRow { #[inline] pub fn new(day: N, item: N, kind: K, quantity: N, cents: C) -> Self { Self { '+', '.join(a for a,_ in mf)+' } } }\n'
    if layout=='soa':
        s+='pub struct Items { sku: Vec<JsString>, name: Vec<JsString>, zone: Vec<Z>, '+', '.join(f'{f}: Vec<N>' for f in F)+' }\nimpl Items {\n'
        al=['sku','name','zone']+F
        s+=' pub fn new() -> Self { Self { '+', '.join(f'{f}: Vec::new()' for f in al)+' } }\n pub fn add(&mut self, r: ItemRow) { '+' '.join(f'self.{f}.push(r.{f});' for f in al)+' }\n #[inline] pub fn len(&self) -> usize { self.id.len() }\n'
        g=lambda f:f'self.{f}[i]'; p=g; hold=''; holdm=''
    elif layout=='inline':
        s+='pub struct Items(Vec<ItemRow>);\nimpl Items {\n pub fn new() -> Self { Self(Vec::new()) }\n pub fn add(&mut self, r: ItemRow) { self.0.push(r); }\n #[inline] pub fn len(&self) -> usize { self.0.len() }\n'
        g=p=lambda f:f'self.0[i].{f}'
    else:
        s+='pub struct Items(SmeltList<::std::rc::Rc<::std::cell::RefCell<ItemRow>>>);\nimpl Items {\n pub fn new() -> Self { Self(SmeltList::from(vec![])) }\n pub fn add(&mut self, r: ItemRow) { self.0.borrow_mut().push(::std::rc::Rc::new(::std::cell::RefCell::new(r))); }\n #[inline] pub fn len(&self) -> usize { self.0.len() }\n'
        g=lambda f:f'self.0.borrow()[i].borrow().{f}'; p=lambda f:f'self.0.borrow()[i].borrow_mut().{f}'
    # the order a list has after a sort: handles move, rows move, columns are rebuilt
    if layout=='soa': s+=' pub fn shuffle(&mut self, r: &Random) { for i in (1..self.len()).rev() { let j = r.next((i + 1) as f64) as usize; '+' '.join(f'self.{f}.swap(i, j);' for f in al)+' } }\n'
    elif layout=='inline': s+=' pub fn shuffle(&mut self, r: &Random) { for i in (1..self.len()).rev() { let j = r.next((i + 1) as f64) as usize; self.0.swap(i, j); } }\n'
    else: s+=' pub fn shuffle(&mut self, r: &Random) { for i in (1..self.len()).rev() { let j = r.next((i + 1) as f64) as usize; self.0.borrow_mut().swap(i, j); } }\n'
    for f in F: s+=f' #[inline] pub fn {f}(&self, i: usize) -> N {{ {g(f)} }}\n'
    s+=f' pub fn sku(&self, i: usize) -> JsString {{ {g("sku")}.clone() }}\n pub fn name(&self, i: usize) -> JsString {{ {g("name")}.clone() }}\n pub fn zone(&self, i: usize) -> Z {{ {g("zone")}.clone() }}\n'
    s+=f' #[inline] pub fn add_on_hand(&mut self, i: usize, q: N) {{ {p("on_hand")} += q; }}\n #[inline] pub fn add_on_order(&mut self, i: usize, q: N) {{ {p("on_order")} += q; }}\n'
    s+=f' #[inline] pub fn take_sold_today(&mut self, i: usize) -> N {{ let v = {g("sold_today")}; {p("sold_today")} = 0 as N; v }}\n'
    s+=f' #[inline] pub fn sale(&mut self, i: usize, q: N, day: N) {{ {p("on_hand")} -= q; {p("sold_today")} += q; {p("sold_total")} += q; {p("last_sale_day")} = day; }}\n}}\n'
    if layout=='soa':
        ns=[a for a,_ in mf]
        s+='pub struct Moves { '+', '.join(f'{a}: Vec<{b}>' for a,b in mf)+' }\nimpl Moves {\n pub fn new() -> Self { Self { '+', '.join(f'{a}: Vec::new()' for a in ns)+' } }\n #[inline] pub fn push(&mut self, m: MoveRow) { '+' '.join(f'self.{a}.push(m.{a});' for a in ns)+' }\n'
        s+=' pub fn rows(self) -> impl Iterator<Item = MoveRow> { '
        e='self.'+ns[0]+'.into_iter()'
        pat=ns[0]
        for a in ns[1:]: e+=f'.zip(self.{a})'; pat=f'({pat}, {a})'
        s+=e+f'.map(|{pat}| MoveRow {{ '+', '.join(ns)+' }) }\n'
        s+=' pub fn cents_of(&self, k: K) -> f64 { let mut c = 0 as C; for (a, b) in self.kind.iter().zip(&self.cents) { if *a == k { c += *b; } } c as f64 }\n pub fn units_sold(&self) -> f64 { let mut c = 0 as C; for (a, b) in self.kind.iter().zip(&self.quantity) { if *a == sale() { c += *b as C; } } c as f64 }\n}\n'
    else:
        cmp='m.kind == "sale"' if kind=='str' else 'm.kind == K::Sale'
        s+='pub struct Moves(Vec<MoveRow>);\nimpl Moves {\n pub fn new() -> Self { Self(Vec::new()) }\n #[inline] pub fn push(&mut self, m: MoveRow) { self.0.push(m); }\n pub fn rows(self) -> impl Iterator<Item = MoveRow> { self.0.into_iter() }\n'
        s+=f' pub fn cents_of(&self, k: K) -> f64 {{ let mut c = 0 as C; for m in &self.0 {{ if m.kind == k {{ c += m.cents; }} }} c as f64 }}\n pub fn units_sold(&self) -> f64 {{ let mut c = 0 as C; for m in &self.0 {{ if {cmp} {{ c += m.quantity as C; }} }} c as f64 }}\n}}\n'
    return s
def crate(name, *a):
    d=root/'v'/name; shutil.rmtree(d, ignore_errors=True); shutil.copytree(root/'v/depot-base', d)
    m=(d/'src/main.rs').read_text()
    m=re.sub(r'\nfn main\(\)[^\n]*\{', '\nmod hand;\nmod store;\nfn main() { hand::run(); }\n#[allow(dead_code)]\nfn generated_main() {', m, count=1)
    m=re.sub(r'(?m)^#!\[forbid\(unsafe_code\)\]','',m)
    (d/'src/main.rs').write_text(m); (d/'src/hand.rs').write_text(hand); (d/'src/store.rs').write_text(store(*a))
crate('h1-ref','str','handle','f64',False)
crate('h2-enum','enum','handle','f64',False)
crate('h3-inline','enum','inline','f64',False)
crate('h3s-inline-str','str','inline','f64',False)
crate('h4-soa','enum','soa','f64',False)
crate('h5-inline-int','enum','inline','int',False)
crate('h6-inline-dead','enum','inline','f64',True)
crate('h7-soa-int','enum','soa','int',False)
