// Hand-written port of orders.
use std::collections::{HashMap, HashSet};
enum Kind<'a> { Placed { customer: &'a str, cents: i64 }, Paid { cents: i64 }, Shipped { tracking: &'a str }, Cancelled }
struct Event<'a> { id: u32, order: u32, kind: Kind<'a> }
#[derive(PartialEq)]
enum Status { Pending, Paid, Shipped, Cancelled }
struct Order<'a> { customer: &'a str, cents: i64, status: Status }
#[allow(dead_code)]
struct Notice<'a> { customer: &'a str, order: u32, tracking: &'a str }
#[derive(Default)]
struct Report { orders: usize, paid_cents: i64, shipped: u32, cancelled: u32, duplicates: u32, rejected: u32 }

fn replay<'a>(events: &'a [Event<'a>], mut notify: impl FnMut(Notice<'a>)) -> Report {
    let mut seen = HashSet::new();
    let mut orders: HashMap<u32, Order> = HashMap::new();
    let mut r = Report::default();
    for event in events {
        if !seen.insert(event.id) { r.duplicates += 1; continue; }
        let order = orders.get_mut(&event.order);
        match (&event.kind, order) {
            (Kind::Placed { customer, cents }, None) if *cents > 0 => { orders.insert(event.order, Order { customer, cents: *cents, status: Status::Pending }); }
            (Kind::Paid { cents }, Some(order)) if order.status == Status::Pending && *cents == order.cents => { order.status = Status::Paid; r.paid_cents += cents; }
            (Kind::Shipped { tracking }, Some(order)) if order.status == Status::Paid => { order.status = Status::Shipped; r.shipped += 1; notify(Notice { customer: order.customer, order: event.order, tracking }); }
            (Kind::Cancelled, Some(order)) if order.status == Status::Pending => { order.status = Status::Cancelled; r.cancelled += 1; }
            _ => r.rejected += 1,
        }
    }
    r.orders = orders.len();
    r
}
fn main() {
    let names: Vec<(String, String)> = (1..=320).map(|id| (format!("Customer {id}"), format!("PKG-{id}"))).collect();
    let mut events = Vec::new();
    let mut next = 1;
    for id in 1..=320u32 {
        let (customer, tracking) = &names[id as usize - 1];
        let cents = 100 + i64::from(id);
        let mut add = |kind| { events.push(Event { id: next, order: id, kind }); next += 1; };
        add(Kind::Placed { customer, cents });
        add(if id % 5 != 0 { Kind::Paid { cents } } else { Kind::Cancelled });
        if id % 5 < 3 { add(Kind::Shipped { tracking }); }
        if id % 10 == 0 { events.push(Event { id: next - 1, order: id, kind: Kind::Cancelled }); }
    }
    let mut checksum = 0;
    for _ in 0..1000 {
        let mut notices = Vec::new();
        let r = replay(&events, |notice| notices.push(notice));
        checksum += r.paid_cents + i64::from(r.rejected + r.duplicates) + notices.len() as i64;
    }
    println!("{checksum}");
    let r = replay(&events, |_| {});
    println!("{{\"orders\":{},\"paidCents\":{},\"shipped\":{},\"cancelled\":{},\"duplicates\":{},\"rejected\":{}}}", r.orders, r.paid_cents, r.shipped, r.cancelled, r.duplicates, r.rejected);
}
