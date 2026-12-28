import pathlib,re,sys
d=pathlib.Path(sys.argv[1]); n0=sum(len(re.findall(r'\.clone\(\)',(d/f).read_text())) for f in('orders.rs','pricing.rs','stock.rs','report.rs'))
def ed(f,*R):
    t=(d/f).read_text()
    if f=='main.rs': i=t.index('fn main()'); h,t=t[:i],t[i:]
    else: h=''
    for a,b,*n in R:
        c=t.count(a); assert c==(n[0] if n else 1),(f,a,c); t=t.replace(a,b)
    (d/f).write_text(h+t)
ed('main.rs',('parse_orders(_smelt_tmp_8)','parse_orders(&_smelt_tmp_8)'),('empty_stock(_smelt_tmp_10,','empty_stock(&_smelt_tmp_10,'),
 ('reserve(stock.clone(), order.clone())','reserve(&mut stock, &order)'),('report(priced.clone(), JsString::from("EUR"))','report(&priced, &JsString::from("EUR"))'))
ed('orders.rs',('parse_line(text: JsString)','parse_line(text: &JsString)'),('normalize(text: JsString)','normalize(text: &JsString)'),('is_blank(text: JsString)','is_blank(text: &JsString)'),
 ('parse_order(row: JsString)','parse_order(row: &JsString)'),('is_valid(id: JsString, customer: Customer, lines: SmeltList<Line>)','is_valid(id: &JsString, customer: &Customer, lines: &SmeltList<Line>)'),
 ('count_items(lines: SmeltList<Line>)','count_items(lines: &SmeltList<Line>)'),('parse_orders(text: JsString)','parse_orders(text: &JsString)'),
 ('normalize(sku)','normalize(&sku)'),('is_blank(trimmed.clone())','is_blank(&trimmed)'),
 ('Rc<dyn Fn(JsString, f64','Rc<dyn Fn(&JsString, f64'),('closure_arg_0: JsString','closure_arg_0: &JsString',2),('(smelt_callback)(smelt_item.clone(),','(smelt_callback)(smelt_item,'),
 ('is_valid(_smelt_tmp_13.clone(), customer.clone(), lines.clone())','is_valid(&_smelt_tmp_13, &customer, &lines)'),
 ('is_blank(customer.name.clone())','is_blank(&customer.name)'),
 ('row = _smelt_tmp_5[_smelt_tmp_6].clone();','let row = &_smelt_tmp_5[_smelt_tmp_6];'),('    let mut row: JsString;\n',''))
ed('pricing.rs',('unit_price(sku: JsString)','unit_price(sku: &JsString)'),('discount(lines: SmeltList<Line>, customer: Customer)','discount(lines: &SmeltList<Line>, customer: &Customer)'),
 ('is_loyal(customer: Customer)','is_loyal(customer: &Customer)'),('_smelt_tmp_1: JsString = customer.name.clone()','_smelt_tmp_1: &JsString = &customer.name'),
 ('tax_rate(country: JsString)','tax_rate(country: &JsString)'),('country == "IT"','*country == "IT"'),('line_total(line_1: Line)','line_total(line_1: &Line)'),
 ('unit_price(line_1.sku.clone())','unit_price(&line_1.sku)'),('net(order: Order)','net(order: &Order)'),('_smelt_tmp_3: SmeltList<Line> = order.lines.clone()','_smelt_tmp_3: &SmeltList<Line> = &order.lines'),
 ('line_total(line_1)','line_total(&line_1)'),('discount(order.lines.clone(), order.customer.clone())','discount(&order.lines, &order.customer)'),
 ('label_for(order: Order,','label_for(order: &Order,'),('customer: Customer = order.customer.clone()','customer: &Customer = &order.customer'),
 ('net(order.clone())','net(&order)'),('label_for(order.clone(),','label_for(&order,'),('    let _smelt_tmp_5: Customer;\n',''),('_smelt_tmp_5 = order.customer.clone()','let _smelt_tmp_5: &Customer = &order.customer'),
 ('tax_rate(_smelt_tmp_5.country.clone())','tax_rate(&_smelt_tmp_5.country)'))
ed('stock.rs',('empty_stock(skus: SmeltList<JsString>','empty_stock(skus: &SmeltList<JsString>'),('available(stock: SmeltJsMap<JsString, f64>, sku: JsString)','available(stock: &SmeltJsMap<JsString, f64>, sku: &JsString)'),
 ('stock.get(&sku)','stock.get(sku)'),('can_serve(stock: SmeltJsMap<JsString, f64>, lines: SmeltList<Line>)','can_serve(stock: &SmeltJsMap<JsString, f64>, lines: &SmeltList<Line>)'),
 ('    let stock = stock.clone();\n','    let stock = stock;\n',2),('closure_arg_0: Line,','closure_arg_0: &Line,',2),('available(stock.clone(), closure_arg_0.sku.clone())','available(stock, &closure_arg_0.sku)',2),
 ('(smelt_callback)(smelt_item.clone(),','(smelt_callback)(smelt_item,'),('let smelt_array = &lines;','let smelt_array = lines;'),
 ('take(mut stock: SmeltJsMap<JsString, f64>, line_1: Line)','take(stock: &mut SmeltJsMap<JsString, f64>, line_1: &Line)'),('available(stock.clone(), sku.clone())','available(stock, &sku)'),
 ('reserve(stock: SmeltJsMap<JsString, f64>, order: Order)','reserve(stock: &mut SmeltJsMap<JsString, f64>, order: &Order)'),('can_serve(stock.clone(), order.lines.clone())','can_serve(stock, &order.lines)'),
 ('    let _smelt_tmp_5: SmeltList<Line>;\n',''),('_smelt_tmp_5 = order.lines.clone()','let _smelt_tmp_5: &SmeltList<Line> = &order.lines'),('take(stock.clone(), line_1)','take(stock, &line_1)'))
ed('report.rs',('is_notable(label: JsString)','is_notable(label: &JsString)'),('is_notable(priced.label.clone())','is_notable(&priced.label)'),('add(mut row: Row, priced: Priced)','add(row: &Row, priced: &Priced)'),
 ('money(value: f64, currency: JsString)','money(value: f64, currency: &JsString)'),('&currency;','currency;'),
 ('fn line(row: Row, currency: JsString)','fn line(row: &Row, currency: &JsString)'),('row.0.borrow().net.clone(), currency.clone())','row.0.borrow().net.clone(), currency)'),
 ('report(all: SmeltList<Priced>, currency: JsString)','report(all: &SmeltList<Priced>, currency: &JsString)'),
 ('    let mut _smelt_tmp_11: Order;\n    let mut _smelt_tmp_12: Customer;\n',''),('_smelt_tmp_11 = priced.order.clone()','let _smelt_tmp_11: &Order = &priced.order'),('_smelt_tmp_12 = _smelt_tmp_11.customer.clone()','let _smelt_tmp_12: &Customer = &_smelt_tmp_11.customer'),
 ('add(_smelt_tmp_13, priced)','add(&_smelt_tmp_13, &priced)'),('line(row.clone(), currency.clone())','line(&row, currency)'),
 ('    let country = country.clone();\n','    let country = &country;\n',2),('closure_arg_0: Row,','closure_arg_0: &Row,',3),('closure_arg_1: Row|','closure_arg_1: &Row|'),
 ('closure_arg_0.0.borrow().country.clone() == country.clone()','closure_arg_0.0.borrow().country == *country',2),('if (smelt_callback)(smelt_item.clone(),','if (smelt_callback)(smelt_item,'),
 ('closure_arg_0.0.borrow().country.clone() < closure_arg_1.0.borrow().country.clone()','closure_arg_0.0.borrow().country < closure_arg_1.0.borrow().country'),
 ('dyn Fn(Row, Row)','dyn Fn(&Row, &Row)'),('(smelt_comparator)(smelt_left.clone(), smelt_right.clone())','(smelt_comparator)(smelt_left, smelt_right)'))
n1=sum(len(re.findall(r'\.clone\(\)',(d/f).read_text())) for f in('orders.rs','pricing.rs','stock.rs','report.rs')); print('clones',n0,'->',n1)
