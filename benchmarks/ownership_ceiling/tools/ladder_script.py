# Hand edits of the generated script program, each step on top of the one before.
# c: names that borrow; a: scopes and callbacks on the stack; b: the map and the lists of one owner; s: switch on text without a String; t: tag from the union arm; e: no erased value in call
import re,os,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); base=H+'b/m/nocc-script/'
S=open(base+'src/main.rs').read(); M=open(base+'src/source_main.rs').read()
def sub(s,a,b,n=1):
    assert s.count(a)>=1 and (n==0 or s.count(a)==n),(s.count(a),a[:120]); return s.replace(a,b)
def end(s,j): return min(x for x in(s.find('\n    fn ',j+8),s.find('\n    /// Prototype',j+8),s.find('\n}\n',j)) if x>0)+1
def fn(s,cls,name,new):   # replace one whole method
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index(f'    fn {name}(',i); k=end(s,j); return s[:j]+new.strip('\n')+'\n'+s[k:]
def out(step,s,m):
    d=f'{H}b/m/{step}-script'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d); open(d+'/src/main.rs','w').write(s); open(d+'/src/source_main.rs','w').write(m)
    t=open(d+'/Cargo.toml').read(); open(d+'/Cargo.toml','w').write(t.replace('nocc-script',step+'-script'))
V='Option<SmeltUnion47>'; ER='Box<dyn std::error::Error>'
ERR=re.search(r'    return Err::<_, Box<dyn std::error::Error>>\(smelt_throw\(.*?_smelt_tmp_10\.into.*?\n',S).group(0)
# --- c
s=S
s=fn(s,'Scope','get',f'''
    fn get(&self, name: &JsString) -> Result<{V}, {ER}> {{
    let scope = self.0.borrow();
    if let Some(value) = scope.values.get(name) {{ return Ok(value); }}
    if let Some(parent) = &scope.parent {{ return parent.get(name); }}
    let _smelt_tmp_10: JsString = smelt_text!("unknown name ").clone() + name;
{ERR}    }}
''')
s=fn(s,'Scope','set',f'''
    fn set(&self, name: &JsString, value: {V}) -> Result<(), {ER}> {{
    let scope = self.0.borrow();
    if scope.values.contains_key(name) {{ scope.values.insert(name.clone(), value); return Ok(()); }}
    if let Some(parent) = &scope.parent {{ return parent.set(name, value); }}
    let _smelt_tmp_10: JsString = smelt_text!("unknown name ").clone() + name;
{ERR}    }}
''')
s=fn(s,'Interpreter','run',f'''
    fn run(&self, program: SmeltList<SmeltUnion56>) -> Result<(), {ER}> {{
    let globals = self.0.borrow().globals.clone();
    self.block(&program, &globals)?;
    return Ok(());
    }}
''')
s=fn(s,'Interpreter','block',f'''
    fn block(&self, list: &SmeltList<SmeltUnion56>, scope: &Scope) -> Result<(), {ER}> {{
    for statement in list.borrow().iter() {{
    self.statement(statement, scope)?;
    if self.0.borrow().returned.is_some() {{ return Ok(()); }}
    }}
    return Ok(());
    }}
''')
def tag(var,arms): return 'match match '+var+' { '+', '.join(f'{u} => {p}' for u,p in arms)+' }.to_string_lossy().as_str() {'
def arms(u,n,rc=()): return [(f'SmeltUnion{u}::M{i}(arm)', 'arm.type_.clone()' if i not in rc else 'arm.0.borrow().type_.clone()') for i in range(n)]
T56=tag('s',arms(56,7)); T51=tag('e',arms(51,4,(1,)))
STAT=f'''
    fn statement(&self, s: &SmeltUnion56, scope: &Scope) -> Result<(), {ER}> {{
    {T56}
        "let" => {{ let SmeltUnion56::M3(s) = s else {{ unreachable!() }}; let v = self.evaluate(&s.value, scope)?; scope.define(s.name.clone(), v); }}
        "assign" => {{ let SmeltUnion56::M4(s) = s else {{ unreachable!() }}; let v = self.evaluate(&s.value, scope)?; scope.set(&s.name, v)?; }}
        "if" => {{ let SmeltUnion56::M0(s) = s else {{ unreachable!() }};
    let list = if self.evaluate(&s.test, scope)? == Some(SmeltUnion47::M1(true)) {{ &s.then }} else {{ &s.otherwise }};
    let inner = Scope::new(Some(scope.clone()));
    self.block(list, &inner)?; }}
        "while" => {{ let SmeltUnion56::M1(s) = s else {{ unreachable!() }};
    while self.evaluate(&s.test, scope)? == Some(SmeltUnion47::M1(true)) {{
    let inner = Scope::new(Some(scope.clone()));
    self.block(&s.body, &inner)?;
    if self.0.borrow().returned.is_some() {{ return Ok(()); }}
    }} }}
        "function" => {{ let SmeltUnion56::M2(s) = s else {{ unreachable!() }}; self.0.borrow_mut().functions.insert(s.name.clone(), s.fn_.clone()); }}
        "return" => {{ let SmeltUnion56::M5(s) = s else {{ unreachable!() }}; let v = self.evaluate(&s.value, scope)?; self.0.borrow_mut().returned = Some(v); }}
        "expression" => {{ let SmeltUnion56::M6(s) = s else {{ unreachable!() }}; self.evaluate(&s.value, scope)?; }}
        _ => {{}}
    }}
    return Ok(());
    }}
'''
CB=f'''let args: SmeltList<{V}> = SmeltList::from({{ let smelt_callback: ::std::rc::Rc<dyn Fn(&SmeltUnion51, f64) -> Result<{V}, {ER}> + '_> = ::std::rc::Rc::new(|arg: &SmeltUnion51, _: f64| self.evaluate(arg, scope)); e.args.borrow().iter().enumerate().map(|(i, item)| smelt_callback(item, i as f64)).collect::<Result<Vec<_>, _>>()? }});'''
EVAL=f'''
    fn evaluate(&self, e: &SmeltUnion51, scope: &Scope) -> Result<{V}, {ER}> {{
    {T51}
        "literal" => {{ let SmeltUnion51::M3(e) = e else {{ unreachable!() }}; return Ok(e.value.clone()); }}
        "variable" => {{ let SmeltUnion51::M0(e) = e else {{ unreachable!() }}; return scope.get(&e.name); }}
        "binary" => {{ let SmeltUnion51::M1(e) = e else {{ unreachable!() }}; let e = e.0.borrow();
    let left = self.evaluate(&e.left, scope)?; let right = self.evaluate(&e.right, scope)?;
    return binary(&e.op, left, right); }}
        "call" => {{ let SmeltUnion51::M2(e) = e else {{ unreachable!() }};
    {CB}
    return self.call(&e.callee, &args); }}
        _ => {{ return Ok(None::<SmeltUnion47>); }}
    }}
    }}
'''
s=fn(s,'Interpreter','statement',STAT); s=fn(s,'Interpreter','evaluate',EVAL)
i=s.index('\nimpl Interpreter {\n'); j=s.index('    fn call(&self',i); k=end(s,j); call=s[j:k]
call=sub(call,f'name: JsString, args: SmeltList<{V}>',f'name: &JsString, args: &SmeltList<{V}>'); call=sub(call,'let _smelt_tmp_10: bool = name == "print";','let _smelt_tmp_10: bool = *name == "print";')
call=sub(call,'functions.get(&name)','functions.get(name)'); call=sub(call,'.clone() + &name;','.clone() + name;'); call=sub(call,'let smelt_array = &args;','let smelt_array = args;'); call=sub(call,'self.block(_smelt_tmp_36.body, scope)?','self.block(&_smelt_tmp_36.body, &scope)?')
s=s[:j]+call+s[k:]
# The erased members of the two classes are never used here: leave out the entries that call the changed methods.
def dropmembers(s,cls,names):
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index('\n}\n',i); b=s[i:j]
    for n in names: b=re.sub(r'\n        smelt_proto_entries\.push\(\("__smelt_method:'+n+r'"[^\n]*',' ',b)
    return s[:i]+b+s[j:]
s=dropmembers(s,'Scope',['get','set','define']); s=dropmembers(s,'Interpreter',['run','block','statement','call'])
out('c',s,M); c=s
# --- a: scopes on the stack, the callback of `map` called directly, the argument list a Vec
s=c
STACK='''
struct StackScope<'p> { parent: Option<&'p StackScope<'p>>, values: SCOPEMAP<JsString, Option<SmeltUnion47>> }
impl<'p> StackScope<'p> {
    fn new(parent: Option<&'p StackScope<'p>>) -> Self { StackScope { parent, values: SCOPEMAP::new() } }
    fn define(&self, name: JsString, value: Option<SmeltUnion47>) { self.values.insert(name, value); }
    fn get(&self, name: &JsString) -> Result<Option<SmeltUnion47>, Box<dyn std::error::Error>> {
    let mut scope = Some(self);
    while let Some(here) = scope { if let Some(value) = here.values.get(name) { return Ok(value); } scope = here.parent; }
    let _smelt_tmp_10: JsString = smelt_text!("unknown name ").clone() + name;
ERR    }
    fn set(&self, name: &JsString, value: Option<SmeltUnion47>) -> Result<(), Box<dyn std::error::Error>> {
    let mut scope = Some(self);
    while let Some(here) = scope { if here.values.contains_key(name) { here.values.insert(name.clone(), value); return Ok(()); } scope = here.parent; }
    let _smelt_tmp_10: JsString = smelt_text!("unknown name ").clone() + name;
ERR    }
}
'''.replace('ERR',ERR)
s=s.replace('\nimpl Interpreter {\n',STACK.replace('SCOPEMAP','SmeltJsMap')+'\nimpl Interpreter {\n',1)
i=s.index('\nimpl Interpreter {\n'); j=s.index('\n}\n',i); b=s[i:j]
b=b.replace('scope: &Scope','scope: &StackScope<\'_>, globals: &StackScope<\'_>').replace('let inner = Scope::new(Some(scope.clone()));','let inner = StackScope::new(Some(scope));')
b=re.sub(r'self\.(evaluate|block|statement)\(([^;{]*?), (scope|&inner|&scope)\)',r'self.\1(\2, \3, globals)',b)
b=sub(b,'let globals = self.0.borrow().globals.clone();\n    self.block(&program, &globals)?;','let globals = StackScope::new(None);\n    self.block(&program, &globals, &globals)?;')
b=sub(b,f'args: &SmeltList<{V}>)',f"args: &[{V}], globals: &StackScope<'_>)"); b=sub(b,'self.call(&e.callee, &args)','self.call(&e.callee, &args, globals)')
b=sub(b,CB.replace('self.evaluate(arg, scope)','self.evaluate(arg, scope, globals)'),f'let args: Vec<{V}> = e.args.borrow().iter().map(|arg| self.evaluate(arg, scope, globals)).collect::<Result<Vec<_>, _>>()?;')
b=sub(b,'let scope: Scope;',"let scope: StackScope<'_>;"); b=re.sub(r'let _smelt_tmp_21: Scope = Scope::new\(Some\([^\n]*',"let _smelt_tmp_21: StackScope<'_> = StackScope::new(Some(globals));",b)
b=sub(b,'args.borrow().get(smelt_index)','args.get(smelt_index)')
m=re.search(r'    _smelt_tmp_13 = Into::<SmeltList<_>>::into\(\{ let smelt_callback = .*?smelt_value \}\);\n',b,re.S).group(0)
b=sub(b,m,'    _smelt_tmp_13 = SmeltList::from(args.iter().map(|arg| match arg { None => smelt_text!("null").clone(), Some(SmeltUnion47::M0(t)) => t.clone(), Some(SmeltUnion47::M1(t)) => JsString::from(t.to_string()), Some(SmeltUnion47::M2(t)) => JsString::from(smelt_number_to_string(*t)) }).collect::<Vec<_>>());\n')
s=s[:i]+b+s[j:]; out('a',s,M); a=s
# --- b: the map of a scope has one owner: no Rc, no identity
OWN='''
struct OwnMap<K, V>(::std::cell::RefCell<SmeltJsMapStore<K, V>>);
impl<K: SmeltKey + Clone, V: Clone> OwnMap<K, V> {
    fn new() -> Self { OwnMap(::std::cell::RefCell::new(SmeltJsMapStore::new())) }
    fn contains_key(&self, key: &K) -> bool { let hash = SmeltJsMapStore::<K, V>::hash_of(key); self.0.borrow().position(key, hash).is_some() }
    fn get(&self, key: &K) -> Option<V> { let hash = SmeltJsMapStore::<K, V>::hash_of(key); let store = self.0.borrow(); store.entries.get(store.position(key, hash)?).map(|(_, value)| value.clone()) }
    fn insert(&self, key: K, value: V) -> Option<V> { let hash = SmeltJsMapStore::<K, V>::hash_of(&key); let mut store = self.0.borrow_mut(); let existing = store.position(&key, hash); if let Some(slot) = existing { Some(store.replace(slot, value)) } else { store.append(key, value, hash); None } }
}
'''
i=s.index("\nstruct StackScope<"); s=s[:i]+OWN+s[i:].replace('values: SmeltJsMap<','values: OwnMap<',1).replace('values: SmeltJsMap::new()','values: OwnMap::new()',1)
out('b',s,M); b_=s
# --- s: a switch on a text compares code units, it does not build a String
AD='\nfn smelt_switch_text(text: &JsString) -> &\'static str { let u = text.0.as_slice(); for s in ["literal", "variable", "binary", "call", "let", "assign", "if", "while", "function", "return", "expression", "+", "-", "*", "/", "%", "<", ">", "<=", ">="] { if u.len() == s.len() && u.iter().zip(s.bytes()).all(|(a, b)| *a == u16::from(b)) { return s; } } "" }\n'
s=s+AD; i=s.index('\nimpl Interpreter {\n'); s=s[:i]+re.sub(r'match (match [se] \{[^\n]*?\})\.to_string_lossy\(\)\.as_str\(\) \{',lambda m:'match smelt_switch_text('+re.sub(r'\.type_\.clone\(\)','.type_.clone()',m.group(1)).replace('match','&match',1)+') {',s[i:])
n=len(re.findall(r'op[^\n]*\.to_string_lossy\(\)\.as_str\(\)',M)); assert n==1,n
m2=re.sub(r'match ([^\n]*?)\.to_string_lossy\(\)\.as_str\(\) \{',r'match smelt_switch_text(&\1) {',M)
out('s',s,m2)
# --- t: the tag is the arm of the union
for u,names in((56,{'let':3,'assign':4,'if':0,'while':1,'function':2,'return':5,'expression':6}),(51,{'literal':3,'variable':0,'binary':1,'call':2})):
    v='s' if u==56 else 'e'
    s=re.sub(r'match smelt_switch_text\(&match '+v+r' \{[^\n]*',f'match {v} {{',s,count=1)
    for n,k in names.items():
        s,z=re.subn(r'        "'+n+r'" => \{ let SmeltUnion'+str(u)+r'::M\d\(\w\) = \w else \{ unreachable!\(\) \};',f'        SmeltUnion{u}::M{k}({v}) => {{',s); assert z==1,(n,z)
s=sub(s,'        _ => { return Ok(None::<SmeltUnion47>); }\n','')
out('t',s,m2)
# --- e: no erased value between an argument and its parameter
s=re.sub(r'    _smelt_tmp_29 = _smelt_tmp_28\.map_or_else[^\n]*\n    let _ = scope\.define\(param, [^\n]*\n','    let _ = scope.define(param, _smelt_tmp_28);\n',s,count=1)
assert 'scope.define(param, _smelt_tmp_28)' in s
out('e',s,m2)
# --- h: a small map is a list that is searched, without a hash table
i=s.index('struct OwnMap<K, V>('); j=s.index('\nstruct StackScope',i)
s=s[:i]+'''struct OwnMap<K, V>(::std::cell::RefCell<Vec<(K, V)>>);
impl<K: PartialEq + Clone, V: Clone> OwnMap<K, V> {
    fn new() -> Self { OwnMap(::std::cell::RefCell::new(Vec::new())) }
    fn contains_key(&self, key: &K) -> bool { self.0.borrow().iter().any(|(held, _)| held == key) }
    fn get(&self, key: &K) -> Option<V> { self.0.borrow().iter().find(|(held, _)| held == key).map(|(_, value)| value.clone()) }
    fn insert(&self, key: K, value: V) -> Option<V> { let mut store = self.0.borrow_mut(); match store.iter_mut().find(|(held, _)| *held == key) { Some((_, held)) => Some(::std::mem::replace(held, value)), None => { store.push((key, value)); None } } }
}
'''+s[j:]
out('h',s,m2)
