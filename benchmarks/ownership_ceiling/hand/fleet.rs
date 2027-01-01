// Hand-written port of fleet: customers, depots and orders live in vectors and name each other by position.
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum Status { New, Reserved, Shipped, Cancelled }
const NAMES: [&str; 4] = ["new", "reserved", "shipped", "cancelled"];

struct StockLine { sku: Rc<str>, on_hand: i64, reserved: i64, unit_cents: i64 }
struct Depot { city: &'static str, stock: Vec<StockLine>, by_sku: HashMap<Rc<str>, usize>, moves: u32 }
impl Depot {
    fn find(&self, sku: &str) -> Option<&StockLine> { self.by_sku.get(sku).map(|&i| &self.stock[i]) }
    fn find_mut(&mut self, sku: &str) -> Option<&mut StockLine> { self.by_sku.get(sku).map(|&i| &mut self.stock[i]) }
    fn refill(&mut self, level: i64) -> i64 {
        let mut added = 0;
        for line in &mut self.stock {
            if line.on_hand < level { added += level - line.on_hand; line.on_hand = level; self.moves += 1; }
        }
        added
    }
}
struct OrderLine { sku: Rc<str>, quantity: i64, unit_cents: i64 }
struct Order { id: u32, customer: usize, day: u32, status: Status, depot: Option<usize>, lines: Vec<OrderLine> }
impl Order {
    fn add_line(&mut self, sku: &Rc<str>, quantity: i64, unit_cents: i64) {
        match self.lines.iter_mut().find(|line| line.sku == *sku) {
            Some(same) => same.quantity += quantity,
            None => self.lines.push(OrderLine { sku: sku.clone(), quantity, unit_cents }),
        }
    }
}
struct Customer { id: Rc<str>, name: String, city: &'static str, balance: i64, orders: Vec<usize> }
impl Customer { fn discount(&self) -> f64 { match self.orders.len() { 41.. => 0.1, 16.. => 0.05, _ => 0.0 } } }
struct Invoice { number: String, #[allow(dead_code)] customer: Rc<str>, cents: i64, text: String }

#[derive(Default)]
struct Shop { customers: Vec<Customer>, by_id: HashMap<Rc<str>, usize>, depots: Vec<Depot>, orders: Vec<Order>, open: Vec<usize>, invoices: Vec<Invoice>, counts: [u32; 4], order_of_counts: Vec<usize> }
impl Shop {
    fn count(&mut self, status: Status) {
        let i = status as usize;
        if self.counts[i] == 0 { self.order_of_counts.push(i); }
        self.counts[i] += 1;
    }
    fn order(&mut self, customer: &str, day: u32, wanted: &[(Rc<str>, i64)]) {
        let Some(&customer) = self.by_id.get(customer) else { return };
        let id = self.orders.len();
        let mut order = Order { id: id as u32 + 1, customer, day, status: Status::New, depot: None, lines: Vec::new() };
        for (sku, quantity) in wanted {
            if let Some(line) = self.depots[0].find(sku) { order.add_line(sku, *quantity, line.unit_cents); }
        }
        self.customers[customer].orders.push(id);
        self.orders.push(order);
        self.open.push(id);
        self.count(Status::New);
    }
    fn reserve_all(&mut self) {
        for i in 0..self.open.len() {
            let order = &self.orders[self.open[i]];
            if order.status != Status::New { continue; }
            let city = self.customers[order.customer].city;
            let near = (0..self.depots.len()).filter(|&d| self.depots[d].city == city);
            let candidates: Vec<usize> = near.chain(0..self.depots.len()).collect();
            let depot = candidates.into_iter().find(|&d| try_reserve(&order.lines, &mut self.depots[d]));
            let status = if depot.is_some() { Status::Reserved } else { Status::Cancelled };
            let order = &mut self.orders[self.open[i]];
            order.depot = depot;
            order.status = status;
            self.count(status);
        }
    }
    fn ship(&mut self, day: u32) {
        for i in 0..self.open.len() {
            let order = &mut self.orders[self.open[i]];
            let Some(depot) = order.depot else { continue };
            if order.status != Status::Reserved || order.day >= day { continue; }
            for line in &order.lines {
                if let Some(stock) = self.depots[depot].find_mut(&line.sku) { stock.reserved -= line.quantity; stock.on_hand -= line.quantity; }
            }
            order.status = Status::Shipped;
            let customer = &mut self.customers[order.customer];
            let sum: i64 = order.lines.iter().map(|line| line.quantity * line.unit_cents).sum();
            let cents = (sum as f64 * (1.0 - customer.discount()) + 0.5).floor() as i64;
            customer.balance += cents;
            let mut text = String::new();
            for (n, line) in order.lines.iter().enumerate() {
                if n > 0 { text.push_str(", "); }
                let _ = write!(text, "{} x {}", line.quantity, line.sku);
            }
            self.invoices.push(Invoice { number: format!("INV-{:06}", order.id), customer: customer.id.clone(), cents, text });
            self.count(Status::Shipped);
        }
        let orders = &self.orders;
        self.open.retain(|&i| matches!(orders[i].status, Status::New | Status::Reserved));
    }
    fn best(&self, limit: usize) -> Vec<String> {
        let mut all: Vec<&Customer> = self.customers.iter().collect();
        all.sort_by(|a, b| b.balance.cmp(&a.balance).then_with(|| a.id.cmp(&b.id)));
        all.iter().take(limit).map(|c| format!("{} ({}): {:.2}", c.name, c.city, c.balance as f64 / 100.0)).collect()
    }
}
fn try_reserve(lines: &[OrderLine], depot: &mut Depot) -> bool {
    for (i, line) in lines.iter().enumerate() {
        let done = depot.find_mut(&line.sku).is_some_and(|stock| { let ok = stock.on_hand - stock.reserved >= line.quantity; if ok { stock.reserved += line.quantity; } ok });
        if !done {
            for line in &lines[..i] { if let Some(stock) = depot.find_mut(&line.sku) { stock.reserved -= line.quantity; } }
            return false;
        }
    }
    true
}
struct Random(u64);
impl Random { fn next(&mut self, limit: u64) -> u64 { self.0 = self.0 * 48271 % 2147483647; self.0 % limit } }

fn main() {
    let mut random = Random(20270101);
    let cities = ["Torino", "Milano", "Bari", "Roma", "Padova"];
    let skus: Vec<Rc<str>> = (0..400).map(|i| format!("SKU-{:05}", i * 7).into()).collect();
    let mut shop = Shop::default();
    for city in &cities[..3] {
        let mut depot = Depot { city, stock: Vec::new(), by_sku: HashMap::new(), moves: 0 };
        for sku in &skus {
            let on_hand = 50 + random.next(100) as i64;
            depot.by_sku.insert(sku.clone(), depot.stock.len());
            depot.stock.push(StockLine { sku: sku.clone(), on_hand, reserved: 0, unit_cents: 100 + random.next(9000) as i64 });
        }
        shop.depots.push(depot);
    }
    for i in 0..1500 {
        let id: Rc<str> = format!("C{i}").into();
        shop.by_id.insert(id.clone(), i);
        shop.customers.push(Customer { id, name: format!("Customer {i}"), city: cities[i % 5], balance: 0, orders: Vec::new() });
    }
    let mut refilled = 0;
    for day in 0..60 {
        for _ in 0..2000 {
            let lines = 1 + random.next(6);
            let wanted: Vec<(Rc<str>, i64)> = (0..lines).map(|_| { let sku = skus[random.next(400) as usize].clone(); (sku, 1 + random.next(3) as i64) }).collect();
            shop.order(&format!("C{}", random.next(1510)), day, &wanted);
        }
        shop.reserve_all();
        shop.ship(day);
        for depot in &mut shop.depots { refilled += depot.refill(120); }
    }
    println!("{}", shop.order_of_counts.iter().map(|&i| format!("{}={}", NAMES[i], shop.counts[i])).collect::<Vec<_>>().join(" "));
    println!("{refilled} {}", shop.depots.iter().map(|d| d.moves.to_string()).collect::<Vec<_>>().join("/"));
    println!("{} {}", shop.invoices.len(), shop.invoices.iter().map(|i| i.cents).sum::<i64>());
    println!("{} {}", shop.invoices[1234].number, shop.invoices[1234].text);
    for line in shop.best(5) { println!("{line}"); }
    debug_assert!(shop.depots[0].stock[0].sku.len() == 9);
}
