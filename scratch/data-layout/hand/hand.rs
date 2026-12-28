#![allow(dead_code, unused_variables, clippy::all)]
use super::*;
use crate::store::*;

struct Line { item: N, quantity: N, cents: C }
struct Po { supplier: N, due: N, lines: SmeltList<LineRow>, received: bool }
#[derive(Clone)]
struct LineRow { item: N, quantity: N, cents: C }

fn catalogue(count: f64, random: &Random) -> Items {
    let mut items = Items::new();
    let mut id = 0.0;
    while id < count {
        let rp = 10.0 + random.next(30.0);
        let sku = JsString::from("SKU-") + &JsString::from(smelt_number_to_string(id));
        let name = JsString::from("Article ") + &JsString::from(smelt_number_to_string(id % 700.0));
        let zone = zone_at(random.next(4.0));
        let supplier = random.next(60.0);
        let unit = 50.0 + random.next(5000.0);
        let on_hand = rp + random.next(60.0);
        let rq = 20.0 + random.next(80.0);
        items.add(ItemRow { id: id as N, sku, name, zone, supplier_id: supplier as N, unit_cents: unit as N, on_hand: on_hand as N, on_order: 0 as N, reorder_point: rp as N, reorder_quantity: rq as N, sold_today: 0 as N, sold_total: 0 as N, last_sale_day: -1.0 as N });
        id += 1.0;
    }
    items
}
fn sell(items: &mut Items, i: usize, wanted: N, day: N) -> Option<MoveRow> {
    let have = items.on_hand(i);
    let quantity = if wanted < have { wanted } else { have };
    if quantity == 0 as N { return None; }
    items.sale(i, quantity, day);
    Some(MoveRow::new(day, items.id(i), sale(), quantity, quantity as C * items.unit_cents(i) as C))
}
fn trade(items: &mut Items, day: N, customers: f64, random: &Random) -> Moves {
    let mut out = Moves::new();
    let mut i = 0.0;
    while i < customers {
        let at = random.next(items.len() as f64) as usize;
        if let Some(m) = sell(items, at, (1.0 + random.next(6.0)) as N, day) { out.push(m); }
        if random.next(50.0) == 0.0 && items.on_hand(at) > 0 as N {
            items.add_on_hand(at, -1.0 as N);
            out.push(MoveRow::new(day, items.id(at), loss(), 1 as N, items.unit_cents(at) as C));
        }
        i += 1.0;
    }
    out
}
fn close_day(items: &mut Items) -> f64 {
    let mut sold = 0.0;
    for i in 0..items.len() { sold += items.take_sold_today(i) as f64; }
    sold
}
fn reorder(items: &mut Items, day: N) -> Vec<Po> {
    let mut by: SmeltJsMap<f64, SmeltList<LineRow>> = SmeltJsMap::from([]);
    for i in 0..items.len() {
        if items.on_hand(i) + items.on_order(i) >= items.reorder_point(i) { continue; }
        let q = items.reorder_quantity(i);
        let line = LineRow { item: items.id(i), quantity: q, cents: q as C * items.unit_cents(i) as C };
        items.add_on_order(i, q);
        let s = items.supplier_id(i) as f64;
        match by.get(&s) { None => { by.insert(s, SmeltList::from(vec![line])); } Some(l) => l.borrow_mut().push(line) }
    }
    let mut orders = Vec::new();
    let mut slot = by.smelt_next_slot(0);
    while slot != usize::MAX {
        let e = by.smelt_entry_in(slot).expect("entry");
        orders.push(Po { supplier: e.0 as N, due: day + 1 as N + (e.0 % 4.0) as N, lines: e.1.clone(), received: false });
        slot = by.smelt_next_slot(slot + 1);
    }
    orders
}
fn receive(items: &mut Items, orders: &mut [Po], day: N) -> Moves {
    let mut out = Moves::new();
    for o in orders {
        if o.received || o.due > day { continue; }
        o.received = true;
        for l in o.lines.borrow().iter() {
            let at = l.item as usize;
            items.add_on_hand(at, l.quantity);
            items.add_on_order(at, -l.quantity);
            out.push(MoveRow::new(day, items.id(at), receipt(), l.quantity, l.cents));
        }
    }
    out
}
fn stock_value(items: &Items) -> f64 { let mut c = 0 as C; for i in 0..items.len() { c += items.on_hand(i) as C * items.unit_cents(i) as C; } c as f64 }
fn below(items: &Items) -> f64 { let mut c = 0.0; for i in 0..items.len() { if items.on_hand(i) < items.reorder_point(i) { c += 1.0; } } c }
fn slow(items: &Items, day: N) -> f64 { (0..items.len()).filter(|&i| day - items.last_sale_day(i) > 5 as N && items.on_hand(i) > 0 as N).collect::<Vec<usize>>().len() as f64 }
fn best(items: &Items, limit: usize) -> Vec<JsString> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| (items.sold_total(b), items.id(a)).partial_cmp(&(items.sold_total(a), items.id(b))).unwrap());
    order.iter().take(limit).map(|&i| JsString::new() + &items.sku(i) + &JsString::from(" ") + &items.name(i) + &JsString::from(" ") + &JsString::from(smelt_number_to_string(items.sold_total(i) as f64))).collect()
}
fn n(v: f64) -> String { smelt_number_to_string(v).to_string() }
pub fn run() {
    if let Ok(size) = ::std::env::var("ITEMS") { return scan(size.parse().unwrap()); }
    let random = Random::new(20261228.0);
    let mut items = catalogue(20000.0, &random);
    let mut orders: Vec<Po> = Vec::new();
    let mut history = Moves::new();
    for day in 0..30 {
        let d = day as N;
        for m in receive(&mut items, &mut orders, d).rows() { history.push(m); }
        for m in trade(&mut items, d, 6000.0, &random).rows() { history.push(m); }
        let sold = close_day(&mut items);
        orders.extend(reorder(&mut items, d));
        println!("day {day}: sold {}, value {}, low {}, slow {}", n(sold), n(stock_value(&items)), n(below(&items)), n(slow(&items, d)));
        println!("  revenue {}, losses {}, bought {}, units {}", n(history.cents_of(sale())), n(history.cents_of(loss())), n(history.cents_of(receipt())), n(history.units_sold()));
    }
    let mut totals: Vec<(Z, f64, f64, f64)> = Vec::new();
    for i in 0..items.len() {
        let z = items.zone(i);
        let at = totals.iter().position(|t| t.0 == z).unwrap_or_else(|| { totals.push((z, 0.0, 0.0, 0.0)); totals.len() - 1 });
        totals[at].1 += 1.0; totals[at].2 += items.on_hand(i) as f64; totals[at].3 += items.on_hand(i) as f64 * items.unit_cents(i) as f64;
    }
    totals.sort_by(|a, b| zone_name(&a.0).cmp(&zone_name(&b.0)));
    for t in &totals { println!("{}: {} items, {} units, {}", zone_name(&t.0), n(t.1), n(t.2), n(t.3)); }
    for l in best(&items, 10) { println!("{l}"); }
}

/// Reads two or three fields of every item, over and over; the total work is the same for every size.
fn scan(size: usize) {
    let random = Random::new(20261228.0);
    let mut items = catalogue(size as f64, &random);
    if ::std::env::var("CHURN").is_ok() { items.shuffle(&random); }
    let started = ::std::time::Instant::now();
    let rounds = 40_000_000 / size; let mut sum = 0.0;
    for _ in 0..rounds { sum += stock_value(::std::hint::black_box(&items)); }
    let a = started.elapsed().as_nanos() as f64 / (rounds * size) as f64;
    let started = ::std::time::Instant::now();
    for _ in 0..rounds { sum += close_day(::std::hint::black_box(&mut items)); }
    let b = started.elapsed().as_nanos() as f64 / (rounds * size) as f64;
    println!("{a:.2} {b:.2} {}", sum > 0.0);
}
