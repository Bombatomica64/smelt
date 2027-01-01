
impl OwnMap<JsString, f64> { fn pairs(&self) -> ::std::vec::IntoIter<(JsString, f64)> { self.0.borrow().entries.to_vec().into_iter() } }
#[derive(Default)]
struct StatusMap { counts: [::std::cell::Cell<f64>; 5], order: ::std::cell::RefCell<Vec<Status>> }
impl StatusMap {
    fn bump(&self, status: Status) { let cell = &self.counts[status as usize]; if cell.get() == 0.0 { self.order.borrow_mut().push(status); } cell.set(cell.get() + 1.0); }
    fn pairs(&self) -> ::std::vec::IntoIter<(JsString, f64)> { self.order.borrow().iter().map(|s| (s.text(), self.counts[*s as usize].get())).collect::<Vec<_>>().into_iter() }
}
#[derive(Clone)]
struct PStockLine { sku: JsString, on_hand: f64, unit_cents: f64, reserved: f64 }
impl PStockLine {
    fn new(sku: JsString, on_hand: f64, unit_cents: f64) -> Self { PStockLine { sku, on_hand, unit_cents, reserved: 0.0 } }
    fn reserve(&mut self, quantity: f64) -> bool { if self.on_hand - self.reserved < quantity { return false; } self.reserved += quantity; true }
}
#[derive(Clone)]
struct PDepot(::std::rc::Rc<PDepotInner>);
struct PDepotInner { city: JsString, stock: ::std::cell::RefCell<SmeltJsMapStore<JsString, PStockLine>>, moves: ::std::cell::Cell<f64> }
impl Default for PDepot { fn default() -> Self { PDepot::new(JsString::new(), JsString::new()) } }
impl PDepot {
    fn new(_name: JsString, city: JsString) -> Self { PDepot(::std::rc::Rc::new(PDepotInner { city, stock: ::std::cell::RefCell::new(SmeltJsMapStore::new()), moves: ::std::cell::Cell::new(0.0) })) }
    fn add(&self, line: PStockLine) { let hash = SmeltJsMapStore::<JsString, PStockLine>::hash_of(&line.sku); self.0.stock.borrow_mut().append(line.sku.clone(), line, hash); }
    fn with<R>(&self, sku: &JsString, run: impl FnOnce(&mut PStockLine) -> R) -> Option<R> {
        let hash = SmeltJsMapStore::<JsString, PStockLine>::hash_of(sku); let mut store = self.0.stock.borrow_mut(); let slot = store.position(sku, hash)?; store.entries.get_mut(slot).map(|(_, line)| run(line)) }
    fn refill(&self, level: f64) -> f64 {
        let mut added = 0.0; let mut store = self.0.stock.borrow_mut(); let mut slot = store.entries.next_slot(0);
        while slot != usize::MAX { let line = &mut store.entries.get_mut(slot).expect("an entry").1; if line.on_hand < level { added += level - line.on_hand; line.on_hand = level; self.0.moves.set(self.0.moves.get() + 1.0); } slot = store.entries.next_slot(slot + 1); }
        added }
}
struct POrderLine { sku: JsString, quantity: f64, unit_cents: f64 }
#[derive(Clone)]
struct POrder(::std::rc::Rc<::std::cell::RefCell<POrderInner>>);
struct POrderInner { id: f64, customer: PCustomer, day: f64, status: Status, depot: Option<PDepot>, lines: Vec<POrderLine> }
impl POrder {
    fn add_line(&self, sku: &JsString, quantity: f64, unit_cents: f64) {
        let mut inner = self.0.borrow_mut();
        if let Some(same) = inner.lines.iter_mut().find(|line| line.sku == *sku) { same.quantity += quantity; } else { inner.lines.push(POrderLine { sku: sku.clone(), quantity, unit_cents }); } }
}
#[derive(Clone)]
struct PCustomer(::std::rc::Rc<::std::cell::RefCell<PCustomerInner>>);
struct PCustomerInner { id: JsString, name: JsString, city: JsString, balance: f64, orders: Vec<POrder> }
impl PCustomer {
    fn new(id: JsString, name: JsString, city: JsString) -> Self { PCustomer(::std::rc::Rc::new(::std::cell::RefCell::new(PCustomerInner { id, name, city, balance: 0.0, orders: Vec::new() }))) }
    fn discount(&self) -> f64 { let n = self.0.borrow().orders.len() as f64; if n > 40.0 { 0.1 } else if n > 15.0 { 0.05 } else { 0.0 } }
}
struct PShop { depots: Vec<PDepot>, customers: OwnMap<JsString, PCustomer>, open: ::std::cell::RefCell<Vec<POrder>>, invoices: ::std::cell::RefCell<Vec<Invoice>>, counts: OwnMap<JsString, f64>, next_order: ::std::cell::Cell<f64> }
trait TakeList { fn take_list(&self) -> SmeltList<Invoice>; }
impl TakeList for ::std::cell::RefCell<Vec<Invoice>> { fn take_list(&self) -> SmeltList<Invoice> { SmeltList::from(self.take()) } }
impl PShop {
    fn new(depots: SmeltList<PDepot>) -> Self { PShop { depots: depots.into_vec(), customers: OwnMap::new(), open: Default::default(), invoices: Default::default(), next_order: ::std::cell::Cell::new(1.0), counts: OwnMap::new(),
    //P
    } }
    fn register(&self, customer: PCustomer) { let key = customer.0.borrow().id.clone(); self.customers.insert(key, customer); }
    fn order(&self, customer_id: JsString, day: f64, wanted: &[SmeltRecordbdbcaf0bbc26de18]) -> Option<POrder> {
        let customer = self.customers.get(&customer_id)?; let id = self.next_order.get(); self.next_order.set(id + 1.0);
        let order = POrder(::std::rc::Rc::new(::std::cell::RefCell::new(POrderInner { id, customer: customer.clone(), day, status: Status::New, depot: None, lines: Vec::new() })));
        for want in wanted { if let Some(cents) = self.depots[0].with(&want.sku, |line| line.unit_cents) { order.add_line(&want.sku, want.quantity, cents); } }
        customer.0.borrow_mut().orders.push(order.clone()); self.open.borrow_mut().push(order.clone()); self.count(Status::New); Some(order) }
    fn reserve_all(&self) {
        for order in self.open.borrow().iter() {
            if order.0.borrow().status != Status::New { continue; }
            let all: Vec<&PDepot> = { let o = order.0.borrow(); let c = o.customer.0.borrow(); let mut near: Vec<&PDepot> = self.depots.iter().filter(|depot| depot.0.city == c.city).collect(); near.extend(self.depots.iter()); near };
            let depot = all.iter().find(|depot| Self::try_reserve(&order.0.borrow().lines, depot)).map(|depot| PDepot::clone(depot));
            let status = if depot.is_some() { Status::Reserved } else { Status::Cancelled };
            let mut o = order.0.borrow_mut(); o.depot = depot; o.status = status; self.count(status); } }
    fn try_reserve(lines: &[POrderLine], depot: &PDepot) -> bool {
        for (i, line) in lines.iter().enumerate() {
            if depot.with(&line.sku, |stock| stock.reserve(line.quantity)) != Some(true) { for done in &lines[..i] { depot.with(&done.sku, |stock| stock.reserved -= done.quantity); } return false; } }
        true }
    fn ship(&self, day: f64) {
        for order in self.open.borrow().iter() {
            let mut order = order.0.borrow_mut();
            if order.status != Status::Reserved || order.day >= day { continue; }
            let Some(depot) = &order.depot else { continue };
            for line in &order.lines { depot.with(&line.sku, |stock| { stock.reserved -= line.quantity; stock.on_hand -= line.quantity; }); }
            order.status = Status::Shipped; self.count(Status::Shipped);
            let mut cents = 0.0; for line in &order.lines { cents += line.quantity * line.unit_cents; }
            let cents = smelt_math_round(cents * (1.0 - order.customer.discount()));
            order.customer.0.borrow_mut().balance += cents;
            let texts: Vec<JsString> = order.lines.iter().map(|line| smelt_text!("").clone() + &JsString::from(smelt_number_to_string(line.quantity)) + smelt_text!(" x ") + &line.sku).collect();
            let invoice = Invoice { number: NUMBER, customer_id: order.customer.0.borrow().id.clone(), cents, text: JsString::join(texts.iter(), smelt_text!(", ")) };
            self.invoices.borrow_mut().push(invoice); }
        let kept: Vec<POrder> = self.open.borrow().iter().filter(|order| matches!(order.0.borrow().status, Status::Reserved | Status::New)).cloned().collect(); self.open.replace(kept); }
    fn count(&self, status: Status) { let key = status.text(); let n = self.counts.get(&key).unwrap_or(0.0) + 1.0; self.counts.insert(key, n); }
    fn best(&self, limit: f64) -> SmeltList<JsString> {
        let mut all: Vec<PCustomer> = self.customers.0.borrow().entries.iter().map(|(_, c)| c.clone()).collect();
        all.sort_by(|a, b| { let (a, b) = (a.0.borrow(), b.0.borrow()); b.balance.total_cmp(&a.balance).then_with(|| if a.id < b.id { ::std::cmp::Ordering::Less } else { ::std::cmp::Ordering::Greater }) });
        SmeltList::from(all.iter().take(limit as usize).map(|c| { let c = c.0.borrow(); c.name.clone() + smelt_text!(" (") + &c.city + smelt_text!("): ") + &JsString::from(smelt_number_to_fixed(c.balance / 100.0, 2)) }).collect::<Vec<_>>()) }
}
