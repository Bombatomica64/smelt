# Hand edits of the generated fleet program, each step on top of the one before.
# c: names that borrow; a: callbacks and lists that never leave the frame; b: objects, lists and maps with one owner stored in it; k: the map by status has the enum as key; n: whole numbers as i64 and their text without a float formatter
import re,os,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); base=H+'b/m/nocc-fleet/'
S=open(base+'src/main.rs').read()
def sub(s,a,b,n=1):
    assert s.count(a)==n,(s.count(a),a[:140]); return s.replace(a,b)
def out(step,s):
    d=f'{H}b/m/{step}-fleet'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d); open(d+'/src/main.rs','w').write(s)
    t=open(d+'/Cargo.toml').read(); open(d+'/Cargo.toml','w').write(t.replace('nocc-fleet',step+'-fleet'))
def end(s,j): return min(x for x in(s.find('\n    fn ',j+8),s.find('\n    /// Prototype',j+8),s.find('\n}\n',j)) if x>0)+1
def fn(s,cls,name,new):
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index(f'    fn {name}(',i); k=end(s,j); return s[:j]+new.strip('\n')+'\n'+s[k:]
def drop(s,cls,names):
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index('\n}\n',i); b=s[i:j]
    for n in names: b=re.sub(r'\n        smelt_proto_entries\.push\(\("__smelt_method:'+n+r'"[^\n]*',' ',b)
    return s[:i]+b+s[j:]
RC='::std::rc::Rc::new('
# --- c
s=S
s=fn(s,'Depot','find','    fn find(&self, sku: &JsString) -> Option<StockLine> { self.0.borrow().stock.get(sku) }')
s=drop(s,'Depot',['find']); s=drop(s,'Order',['addLine']); s=drop(s,'Shop',['tryReserve','order','register'])
s=fn(s,'Order','add_line','''
    fn add_line(&self, sku: &JsString, quantity: f64, unit_cents: f64) -> () {
    let inner = self.0.borrow();
    let same: Option<OrderLine> = { let smelt_callback: ::std::rc::Rc<dyn Fn(&OrderLine) -> bool + '_> = ::std::rc::Rc::new(|line: &OrderLine| line.0.borrow().sku == *sku); inner.lines.borrow().iter().find(|line| smelt_callback(line)).cloned() };
    if let Some(same) = same { let q = same.0.borrow().quantity + quantity; same.0.borrow_mut().quantity = q; }
    else { inner.lines.borrow_mut().push(OrderLine(::std::rc::Rc::new(::std::cell::RefCell::new(OrderLineInner { sku: sku.clone(), quantity: quantity, unit_cents: unit_cents })))); }
    }
''')
s=fn(s,'Order','total','''
    fn total(&self) -> f64 {
    let inner = self.0.borrow();
    let mut cents: f64 = 0.0;
    for line in inner.lines.borrow().iter() { let line = line.0.borrow(); cents = cents + line.quantity * line.unit_cents; }
    return smelt_math_round(cents * (1.0 - inner.customer.discount()));
    }
''')
ORDER='''
    fn order(&self, customer_id: JsString, day: f64, wanted: &WANTED) -> Option<Order> {
    let customer: Customer = self.0.borrow().customers.get(&customer_id)?;
    let id = self.0.borrow().next_order;
    self.0.borrow_mut().next_order = id + 1.0;
    let order: Order = Order::new(id, customer.clone(), day);
    for want in wanted.ITER {
    let line: Option<StockLine> = self.0.borrow().depots.borrow().get(0).unwrap_or_else(|| smelt_throw_absent("Cannot read properties of undefined (reading 'find')")).find(&want.sku);
    if let Some(line) = line { order.add_line(&want.sku, want.quantity, line.0.borrow().unit_cents); }
    }
    customer.0.borrow().orders.borrow_mut().push(order.clone());
    self.0.borrow().open.borrow_mut().push(order.clone());
    self.count(Status::New);
    return Some(order);
    }
'''
REC='SmeltRecordbdbcaf0bbc26de18'
s=fn(s,'Shop','order',ORDER.replace('WANTED',f'SmeltList<{REC}>').replace('ITER','borrow().iter()'))
RES='''
    fn reserve_all(&self) -> () {
    let open: SmeltList<Order> = self.0.borrow().open.clone();
    for order in open.borrow().iter() {
    if order.0.borrow().status != Status::New { continue; }
    let depots: SmeltList<Depot> = self.0.borrow().depots.clone();
    FIND
    match depot {
    None => { order.0.borrow_mut().status = Status::Cancelled; self.count(Status::Cancelled); }
    Some(depot) => { order.0.borrow_mut().depot = Some(depot); order.0.borrow_mut().status = Status::Reserved; self.count(Status::Reserved); }
    }
    }
    }
'''
s=fn(s,'Shop','reserve_all',RES.replace('FIND','''let near: SmeltList<Depot> = { let smelt_callback: ::std::rc::Rc<dyn Fn(&Depot) -> bool + '_> = ::std::rc::Rc::new(|depot: &Depot| depot.0.borrow().city == order.0.borrow().customer.0.borrow().city); SmeltList::from(depots.borrow().iter().filter(|depot| smelt_callback(depot)).cloned().collect::<Vec<_>>()) };
    let all: SmeltList<Depot> = SmeltList::from({ let mut smelt_concat = near.into_owned_vec_reserving(depots.len()); smelt_concat.extend(depots.borrow().iter().cloned()); smelt_concat });
    let depot: Option<Depot> = { let smelt_callback: ::std::rc::Rc<dyn Fn(&Depot) -> bool + '_> = ::std::rc::Rc::new(|depot: &Depot| self.try_reserve(order, depot)); all.borrow().iter().find(|depot| smelt_callback(depot)).cloned() };'''))
s=fn(s,'Shop','try_reserve','''
    fn try_reserve(&self, order: &Order, depot: &Depot) -> bool {
    let inner = order.0.borrow(); let lines = inner.lines.borrow();
    for (i, line) in lines.iter().enumerate() {
    let line = line.0.borrow();
    let stock: Option<StockLine> = depot.find(&line.sku);
    if !stock.is_some_and(|stock| stock.reserve(line.quantity)) {
    for done in &lines[..i] { let done = done.0.borrow(); if let Some(stock) = depot.find(&done.sku) { stock.release(done.quantity); } }
    return false;
    }
    }
    return true;
    }
''')
SHIP='''
    fn ship(&self, day: f64) -> () {
    let open: SmeltList<Order> = self.0.borrow().open.clone();
    for order in open.borrow().iter() {
    let depot: Option<Depot> = { let o = order.0.borrow(); if o.status != Status::Reserved || o.day >= day { None } else { o.depot.clone() } };
    let Some(depot) = depot else { continue };
    for line in order.0.borrow().lines.borrow().iter() { let line = line.0.borrow(); if let Some(stock) = depot.find(&line.sku) { stock.ship(line.quantity); } }
    order.0.borrow_mut().status = Status::Shipped;
    self.count(Status::Shipped);
    let cents = order.total();
    let order = order.0.borrow();
    order.customer.charge(cents);
    TEXTS
    let invoice = Invoice { number: NUMBER, customer_id: order.customer.0.borrow().id.clone(), cents: cents, text: JsString::join(texts.ITER, smelt_text!(", ")) };
    self.0.borrow().invoices.borrow_mut().push(invoice);
    }
    OPEN
    self.0.borrow_mut().open = kept;
    }
'''
NUM=re.search(r'_smelt_tmp_30 = (\{ let smelt_value = .*?\});\n',S).group(1)
NUMBER='smelt_text!("INV-").clone() + &{ let _smelt_tmp_29 = JsString::from(smelt_number_to_string(order.id)); '+NUM+' }'
LINE='{ let line = line.0.borrow(); smelt_text!("").clone() + &JsString::from(smelt_number_to_string(line.quantity)) + smelt_text!(" x ") + &line.sku }'
s=fn(s,'Shop','ship',SHIP.replace('NUMBER',NUMBER).replace('ITER','borrow().iter()').replace('TEXTS',"let texts: SmeltList<JsString> = { let smelt_callback: ::std::rc::Rc<dyn Fn(&OrderLine) -> JsString> = ::std::rc::Rc::new(|line: &OrderLine| "+LINE+"); SmeltList::from(order.lines.borrow().iter().map(|line| smelt_callback(line)).collect::<Vec<_>>()) };")
  .replace('OPEN',"let kept: SmeltList<Order> = { let smelt_callback: ::std::rc::Rc<dyn Fn(&Order) -> bool> = ::std::rc::Rc::new(|order: &Order| matches!(order.0.borrow().status, Status::Reserved | Status::New)); SmeltList::from(open.borrow().iter().filter(|order| smelt_callback(order)).cloned().collect::<Vec<_>>()) };"))
s=sub(s,'shop.order(_smelt_tmp_64, day, wanted)','shop.order(_smelt_tmp_64, day, &wanted)')
out('c',s); c=s
# --- a
s=re.sub(r"let smelt_callback: ::std::rc::Rc<dyn Fn\([^=]*?> = ::std::rc::Rc::new\((\|.*?)\); (?=inner\.|SmeltList::from\(|all\.|order\.)",r'let smelt_callback = \1; ',s)
assert 'Rc<dyn Fn(&O' not in s and 'Rc<dyn Fn(&D' not in s
s=sub(s,'let near: SmeltList<Depot> = {','let near: Vec<Depot> = {'); s=sub(s,'SmeltList::from(depots.borrow().iter().filter(|depot| smelt_callback(depot)).cloned().collect::<Vec<_>>())','depots.borrow().iter().filter(|depot| smelt_callback(depot)).cloned().collect::<Vec<_>>()')
s=sub(s,'let all: SmeltList<Depot> = SmeltList::from({ let mut smelt_concat = near.into_owned_vec_reserving(depots.len());','let all: Vec<Depot> = ({ let mut smelt_concat = near;'); s=sub(s,'all.borrow().iter().find','all.iter().find')
s=sub(s,'let texts: SmeltList<JsString> = {','let texts: Vec<JsString> = {'); s=sub(s,'SmeltList::from(order.lines.borrow().iter().map(|line| smelt_callback(line)).collect::<Vec<_>>())','order.lines.borrow().iter().map(|line| smelt_callback(line)).collect::<Vec<_>>()'); s=sub(s,'JsString::join(texts.borrow().iter()','JsString::join(texts.iter()')
s=sub(s,f'wanted: &SmeltList<{REC}>',f'wanted: &[{REC}]'); s=sub(s,'for want in wanted.borrow().iter()','for want in wanted.iter()')
s=re.sub(r'let mut wanted: SmeltList<'+REC+'>;',f'let mut wanted: Vec<{REC}>;',s); s=sub(s,'wanted = SmeltList::from({ let smelt_list_items: Vec<'+REC+'> = vec![]; smelt_list_items });','wanted = Vec::new();'); s=sub(s,'wanted.borrow_mut().push','wanted.push')
out('a',s); a=s
# --- b: StockLine lives in the map of its depot, OrderLine in the list of its order, every list and map in the object that owns it. Order, Customer and Depot keep their counts: they have several owners.
OWN=open(H+'tools/ladder_script.py').read(); OWN=re.search(r"OWN='''(.*?)'''",OWN,re.S).group(1)
i=s.index('\nimpl StockLine {\n'); head=s[:i]; main=head[head.index('\nfn main() {'):]; head=head[:head.index('\nfn main() {')]
P=open(H+'tools/fleet_own.rs').read().replace('NUMBER',NUMBER)
main=main.replace('"Customer "','"Cust@ "').replace('"Depot "','"Dep@ "').replace('depots.clone()','SmeltList::from(depots.to_vec())')
for n in('StockLine','Depot','Customer','Order','Shop'): main=re.sub(r'\b'+n+r'\b(?!\()','P'+n,main)
main=main.replace('shop.0.borrow().counts.clone().iter()','shop.counts.pairs()').replace('shop.0.borrow().invoices.clone()','shop.invoices.take_list()').replace('shop.0.borrow().invoices.len()','shop.invoices.borrow().len()')
main=re.sub(r'    _smelt_tmp_86 = .*?\n    \}\); shop[^\n]*\n','    _smelt_tmp_86 = shop.invoices.borrow().iter().fold(0.0, |sum, invoice| sum + invoice.cents);\n',main,flags=re.S)
main=main.replace('shop.order(_smelt_tmp_64, day, &wanted)','shop.order(_smelt_tmp_64, day, &wanted)')
main=re.sub(r'    _smelt_tmp_90 = shop\.[^\n]*\n','    _smelt_tmp_90 = _smelt_tmp_88.clone();\n',main); main=re.sub(r'let _ = shop\.register\((\w+)\);',r'shop.register(\1);',main)
main=main.replace('closure_arg_0.0.borrow().moves','closure_arg_0.0.moves.get()')
main=main.replace('Cust@','Customer').replace('Dep@','Depot')
tail=s[s.index('\nfn __smelt_from_unknown_record_0'):]
b=head+OWN+P+main+s[i:]
out('b',b)
# --- k
k=sub(b,'counts: OwnMap<JsString, f64>','counts: StatusMap'); k=sub(k,'counts: OwnMap::new(),\n    //P','counts: StatusMap::default(),\n    //P')
k=sub(k,'let key = status.text(); let n = self.counts.get(&key).unwrap_or(0.0) + 1.0; self.counts.insert(key, n);','self.counts.bump(status);')
out('k',k)
