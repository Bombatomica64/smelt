import re,shutil,pathlib,os
root=pathlib.Path(os.path.expanduser('~/scratch/data-layout'))
T='''#![allow(dead_code, unused_variables)]
use super::*;
%(types)s
macro_rules! arm { ($e:expr, $f:ident) => { match $e { SmeltUnion6::M0(a) => a.$f, SmeltUnion6::M1(a) => a.$f, SmeltUnion6::M2(a) => a.$f, SmeltUnion6::M3(a) => a.$f } } }
#[inline] fn is(e: &SmeltUnion6, n: usize) -> bool { %(is)s }
pub(crate) fn replay(events: SmeltList<SmeltUnion6>, notify: &dyn Fn(Notice) -> ()) -> Report {
    let mut seen: SmeltJsSet<f64> = SmeltJsSet::new();
    let mut orders: SmeltJsMap<f64, %(ty)s> = SmeltJsMap::from([]);
    let (mut paid_cents, mut shipped, mut cancelled, mut duplicates, mut rejected) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let events = events.borrow();
    for event in events.iter() {
        let e = arm!(event, event_id);
        if seen.contains(&e) { duplicates += 1.0; continue; }
        seen.insert(e);
        let id = arm!(event, order_id);
        %(get)s
        if is(event, 0) {
            let SmeltUnion6::M0(p) = event else { unreachable!() };
            if order.is_some() || p.cents <= 0.0 { rejected += 1.0; continue; }
            %(drop)s orders.insert(id, %(new)s);
            continue;
        }
        let Some(%(bind)s) = order else { rejected += 1.0; continue; };
        %(open)s
        if is(event, 1) && order.status == %(pending)s && matches!(event, SmeltUnion6::M1(p) if p.cents == order.cents) {
            order.status = %(paid)s; paid_cents += order.cents;
        } else if is(event, 2) && order.status == %(paid_t)s {
            order.status = %(shipped)s; shipped += 1.0;
            let SmeltUnion6::M2(p) = event else { unreachable!() };
            notify(Notice { customer: order.customer.clone(), order_id: id, tracking: p.tracking.clone() });
        } else if is(event, 3) && order.status == %(pending)s {
            order.status = %(cancelled)s; cancelled += 1.0;
        } else { rejected += 1.0; }
    }
    Report { orders: orders.len() as f64, paid_cents, shipped, cancelled, duplicates, rejected }
}
'''
rows='struct Row { customer: JsString, cents: f64, status: %s }\n'
isstr='''(match e { SmeltUnion6::M0(a) => &a.kind, SmeltUnion6::M1(a) => &a.kind, SmeltUnion6::M2(a) => &a.kind, SmeltUnion6::M3(a) => &a.kind }) == ["placed", "paid", "shipped", "cancelled"][n]'''
isenum='matches!((e, n), (SmeltUnion6::M0(_), 0) | (SmeltUnion6::M1(_), 1) | (SmeltUnion6::M2(_), 2) | (SmeltUnion6::M3(_), 3))'
strs=dict(types=rows%'JsString',pending='"pending"',paid='smelt_lit!("paid")',paid_t='"paid"',shipped='smelt_lit!("shipped")',cancelled='smelt_lit!("cancelled")')
strs['is']=isstr
en=dict(types='#[derive(Clone, Copy, PartialEq)] enum St { Pending, Paid, Shipped, Cancelled }\n'+rows%'St',pending='St::Pending',paid='St::Paid',paid_t='St::Paid',shipped='St::Shipped',cancelled='St::Cancelled')
en['is']=isenum
cell='::std::rc::Rc<::std::cell::RefCell<Row>>'
handle=dict(ty=cell,get='let order = orders.get(&id);',drop='',bind='order',open='let mut order = order.borrow_mut();')
inline=dict(ty='Row',get='let mut store = orders.store.borrow_mut(); let slot = store.position(&id, id.js_key_hash()); let order = slot.and_then(|s| store.entries.get_mut(s)).map(|e| &mut e.1);',drop='drop(store);',bind='order',open='')
def make(n,k,h):
    d=root/'v'/n; shutil.rmtree(d,ignore_errors=True); shutil.copytree(root/'v/orders-lit',d)
    row='Row { customer: p.customer.clone(), cents: p.cents, status: %s }'%('St::Pending' if k is en else 'smelt_lit!("pending")')
    p=dict(k,**h,new=row if h is inline else f'::std::rc::Rc::new(::std::cell::RefCell::new({row}))')
    t=T%p
    if h is inline: t=t.replace('orders.insert(id, ','let _ = orders.store.borrow_mut().append(id, ').replace('));\n            continue;',') , id.js_key_hash());\n            continue;') if False else t
    (d/'src/orders.rs').write_text(t)
    if h is inline:
        m=(d/'src/main.rs').read_text()
        # insert/len ask for V: Clone; a row is moved in, never copied
        t=t.replace('struct Row {','#[derive(Clone)] struct Row {'); (d/'src/orders.rs').write_text(t)
make('o1-ref',strs,handle); make('o2-enum',en,handle); make('o3-inline',en,inline)
