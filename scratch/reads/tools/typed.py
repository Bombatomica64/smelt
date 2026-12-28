# the two typed programs of scratch/data-layout: only the clones of reads through a shared list, map or object taken out
import re,shutil,pathlib,os
A=pathlib.Path(os.path.expanduser('~/scratch/data-layout/v')); N=pathlib.Path(os.path.expanduser('~/scratch/container-reads/n'))
def sub(t,a,b,n=1):
    assert t.count(a)==n,(a,t.count(a)); return t.replace(a,b)
def typ(t,name,new,which=0):
    ms=list(re.finditer(r'let mut %s: ([^;]+);\n'%re.escape(name),t)); m=ms[which]; return t[:m.start()]+(f'let mut {name}: {new};\n' if new else '')+t[m.end():]
def orders(t,kind):
    t=typ(t,'event',None); t=typ(t,'order',None); t=typ(t,'_smelt_tmp_66','&Order')
    t=sub(t,'event = events.borrow()[_smelt_tmp_14].clone();','let smelt_events = events.borrow(); let event = &smelt_events[_smelt_tmp_14];')
    t=sub(t,'order = orders.get(&id);','let smelt_store = orders.store.borrow(); let order = smelt_store.position(&id, id.js_key_hash()).and_then(|slot| smelt_store.entries.get(slot)).map(|entry| &entry.1);')
    t=sub(t,'    orders.insert(id, _smelt_tmp_29);','    drop(smelt_store); orders.insert(id, _smelt_tmp_29);')
    t=sub(t,'    _smelt_tmp_55 = notify(','    drop(smelt_store); drop(smelt_events); _smelt_tmp_55 = notify(')
    for n in ('28','43','53'):
        ty=re.search(r'let mut _smelt_tmp_%s: ([^;]+);'%n,t)[1]; t=typ(t,'_smelt_tmp_'+n,'&'+ty)
    if not kind: return sub(t,'_smelt_tmp_56 = match event {','_smelt_tmp_56 = match event.clone() {')
    out=[]
    for l in t.split('\n'):
        if l.lstrip().startswith('_smelt_tmp_56 = '): continue
        if l.lstrip().startswith('_smelt_tmp_57 = '):
            l='    _smelt_tmp_57 = *(match event { SmeltUnion6::M1(a) => &a.kind, SmeltUnion6::M2(a) => &a.kind, SmeltUnion6::M3(a) => &a.kind, smelt_excluded => smelt_throw_union_arm("object", smelt_excluded.type_name()) }) == "cancelled";'
        elif re.match(r'\s*_smelt_tmp_(33|45) = ',l): l=re.sub(r'\b(value)\.kind\.clone\(\)',r'&\1.kind',l)
        elif re.match(r'\s*_smelt_tmp_21 = ',l): l=re.sub(r'= match (.*) == "placed";',r'= *(match \1) == "placed";',re.sub(r'(smelt_union_arm)\.kind\.clone\(\)',r'&\1.kind',l))
        elif re.match(r'\s*_smelt_tmp_(34|46) = ',l): l=re.sub(r'= (_smelt_tmp_\d+) ==',r'= *\1 ==',l)
        out.append(l)
    t='\n'.join(out); t=typ(t,'_smelt_tmp_56',None)
    for n in ('33','45'): t=typ(t,'_smelt_tmp_'+n,'&JsString')
    return t
GET=re.compile(r'\bitem = (.*)\.and_then\(\|smelt_index\| items\.borrow\(\)\.get\(smelt_index\)\.cloned\(\)\);')
def depot(d,cb):
    p=d/'src/trading.rs'; t=p.read_text()
    t=re.sub(r'let mut item: (Option<Item>|Item);\n','',t)
    t=re.sub(r'\b(item|order) = (items|orders)\.borrow\(\)\[(\w+)\]\.clone\(\);',r'let smelt_\2 = \2.borrow(); let \1 = &smelt_\2[\3];',t)
    t=re.sub(r'let mut order: PurchaseOrder;\n','',t)
    i=t.index('fn receive('); r=t[i:]
    r=typ(r,'line',None); r=sub(r,'line = _smelt_tmp_13.borrow()[_smelt_tmp_14].clone();','let smelt_lines = _smelt_tmp_13.borrow(); let line = &smelt_lines[_smelt_tmp_14];')
    for n in ('19','21','25'): r=typ(r,'_smelt_tmp_'+n,'&Item')
    t=t[:i]+r
    t,n=GET.subn(r'let smelt_items = items.borrow(); let item: Option<&Item> = \1.and_then(|smelt_index| smelt_items.get(smelt_index));',t); assert n==2,n
    i=t.index('fn trade('); j=t.index('fn close_day('); t=t[:i]+typ(typ(t[i:j],'_smelt_tmp_13','&Item'),'_smelt_tmp_28','&Item')+t[j:]
    p.write_text(t)
    p=d/'src/figures.rs'; t=p.read_text()
    t=re.sub(r'let mut item: Item;\n','',t)
    t=re.sub(r'\bitem = items\.borrow\(\)\[(\w+)\]\.clone\(\);',r'let smelt_items = items.borrow(); let item = &smelt_items[\1];',t)
    if cb:
        t=re.sub(r'(closure_arg_[01]): (Item|Movement|ZoneTotal)\b',r'\1: &\2',t)
        t=t.replace('Rc<dyn Fn(ZoneTotal, ZoneTotal)','Rc<dyn Fn(&ZoneTotal, &ZoneTotal)')
        t=t.replace('let smelt_item = (*smelt_item).clone();','').replace('(smelt_comparator)(smelt_left.clone(), smelt_right.clone())','(smelt_comparator)(smelt_left, smelt_right)').replace('(smelt_callback)(smelt_item.clone(),','(smelt_callback)(smelt_item,')
    p.write_text(t)
for lib in ('orders','depot'):
  for base in ('base','lit'):
    for v in ('b0','read','all'):
        l=lib+('lit' if base=='lit' else ''); d=N/f'{l}-{v}'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(A/f'{lib}-{base}',d,ignore=shutil.ignore_patterns('target'))
        c=(d/'Cargo.toml').read_text(); c=re.sub(r'(?m)^name = .*',f'name = "v-{l}-{v}"',c,count=1); c=re.sub(r'\[profile\.release\]\n(?:[^\[\n].*\n?)*','',c)+'\n[profile.release]\nlto = "thin"\ncodegen-units = 1\n'; c=c if '[workspace]' in c else c+'\n[workspace]\n'; (d/'Cargo.toml').write_text(c)
        if v=='b0': continue
        if lib=='orders': p=d/'src/orders.rs'; p.write_text(orders(p.read_text(),v=='all'))
        else: depot(d,v=='all')
