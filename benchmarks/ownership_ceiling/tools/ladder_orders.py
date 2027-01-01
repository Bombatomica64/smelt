# Hand edit of the generated orders program. b: an order is stored in the map itself, its only owner.
import os,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); base=H+'b/m/nocc-orders/'; d=H+'b/m/b-orders/'
shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d); p=d+'src/orders.rs'; s=open(p).read()
for a,b in(('SmeltJsMap<f64, Order>','SmeltJsMap<f64, POrder>'),("Option<::std::cell::Ref<'_, Order>>","Option<::std::cell::Ref<'_, POrder>>"),('_smelt_tmp_29: Order;','_smelt_tmp_29: POrder;'),('_smelt_tmp_66: &Order;','_smelt_tmp_66: &POrder;')):
    assert s.count(a)==1,a; s=s.replace(a,b)
a='Order(::std::rc::Rc::new(::std::cell::RefCell::new(OrderInner {'; assert s.count(a)==1
s=s.replace(a,'POrder(::std::cell::RefCell::new(OrderInner {').replace('CancelledOrPaidOrPendingOrMore::Pending })));','CancelledOrPaidOrPendingOrMore::Pending }));')
s+='\nstruct POrder(::std::cell::RefCell<OrderInner>);\nimpl Clone for POrder { fn clone(&self) -> Self { let o = self.0.borrow(); POrder(::std::cell::RefCell::new(OrderInner { customer: o.customer.clone(), cents: o.cents, status: o.status })) } }\n'; open(p,'w').write(s)
t=open(d+'Cargo.toml').read(); open(d+'Cargo.toml','w').write(t.replace('nocc-orders','b-orders'))
