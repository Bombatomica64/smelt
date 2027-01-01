# Hand edits of the generated sched program, each step on top of the one before.
# c: names that borrow (cursors, arguments); d: the event literal built directly, not as an untyped record; b: events stored in the heap's list, lists and maps in their owner
import re,os,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); base=H+'b/m/nocc-sched/'
S=open(base+'src/main.rs').read()
def sub(s,a,b,n=1):
    assert s.count(a)==n,(s.count(a),a[:140]); return s.replace(a,b)
def out(step,s):
    d=f'{H}b/m/{step}-sched'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d); open(d+'/src/main.rs','w').write(s)
    t=open(d+'/Cargo.toml').read(); open(d+'/Cargo.toml','w').write(t.replace('nocc-sched',step+'-sched'))
def end(s,j): return min(x for x in(s.find('\n    fn ',j+8),s.find('\n    /// Prototype',j+8),s.find('\n}\n',j)) if x>0)+1
def fn(s,cls,name,new):
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index(f'    fn {name}(',i); k=end(s,j); return s[:j]+new.strip('\n')+'\n'+s[k:]
def drop(s,cls,names):
    i=s.index(f'\nimpl {cls} {{\n'); j=s.index('\n}\n',i); b=s[i:j]
    for n in names: b=re.sub(r'\n        smelt_proto_entries\.push\(\("__smelt_method:'+n+r'"[^\n]*',' ',b)
    return s[:i]+b+s[j:]
s=S
s=drop(s,'LruCache',['link','unlink']); s=drop(s,'DueHeap',['before']); s=drop(s,'JobQueue',['push'])
s=fn(s,'LruCache','get','''
    fn get(&self, key: f64) -> Option<f64> {
    let entry: CacheEntry = self.0.borrow().entries.get(&key)?;
    let hits = self.0.borrow().hits + 1.0; self.0.borrow_mut().hits = hits;
    self.unlink(&entry); self.link(&entry);
    let value = entry.0.borrow().value; return Some(value);
    }
''')
s=fn(s,'LruCache','link','''
    fn link(&self, entry: &CacheEntry) -> () {
    let mut cache = self.0.borrow_mut();
    let newest = cache.newest.replace(entry.clone());
    if let Some(newest) = &newest { newest.0.borrow_mut().newer = Some(entry.clone()); }
    { let mut e = entry.0.borrow_mut(); e.older = newest; e.newer = None; }
    if cache.oldest.is_none() { cache.oldest = Some(entry.clone()); }
    }
''')
s=fn(s,'LruCache','unlink','''
    fn unlink(&self, entry: &CacheEntry) -> () {
    let e = entry.0.borrow(); let mut cache = self.0.borrow_mut();
    match &e.newer { None => cache.newest = e.older.clone(), Some(newer) => newer.0.borrow_mut().older = e.older.clone() }
    match &e.older { None => cache.oldest = e.newer.clone(), Some(older) => older.0.borrow_mut().newer = e.newer.clone() }
    }
''')
s=sub(s,'let _ = self.link(entry);','let _ = self.link(&entry);'); s=sub(s,'let _ = self.unlink(old.clone().expect("optional value was absent after narrowing"));','let _ = self.unlink(old.as_ref().expect("optional value was absent after narrowing"));')
s=fn(s,'JobQueue','push','''
    fn push(&self, job: Job) -> () {
    job.0.borrow_mut().next = None::<Job>;
    let mut queue = self.0.borrow_mut();
    match &queue.tail { None => queue.head = Some(job.clone()), Some(tail) => tail.0.borrow_mut().next = Some(job.clone()) }
    queue.tail = Some(job); queue.length = queue.length + 1.0;
    }
''')
s=fn(s,'JobQueue','shift','''
    fn shift(&self) -> Option<Job> {
    let mut queue = self.0.borrow_mut();
    let job = queue.head.take()?;
    queue.head = job.0.borrow_mut().next.take();
    if queue.head.is_none() { queue.tail = None; }
    queue.length = queue.length - 1.0; return Some(job);
    }
''')
# `job = job.next`: each step borrows from the job before it. Safe Rust has to keep every one of those borrows, so the walk is a recursion.
s=fn(s,'JobQueue','waiting','''
    fn waiting(&self, now: f64) -> f64 {
    fn walk(job: &Option<Job>, now: f64, sum: f64) -> f64 { match job { None => sum, Some(job) => { let job = job.0.borrow(); walk(&job.next, now, sum + (now - job.created_at)) } } }
    return walk(&self.0.borrow().head, now, 0.0);
    }
''')
s=sub(s,'fn before(&self, a: Due, b: Due)','fn before(&self, a: &Due, b: &Due)')
s,n=re.subn(r'self\.before\(\((\{ let smelt_element = items\.borrow\(\)\.get\()(.*?)\)\.cloned\(\)\.unwrap_or_else\(\|\| Default::default\(\)\); smelt_element \}\), \((\{ let smelt_element = items\.borrow\(\)\.get\()(.*?)\)\.cloned\(\)\.unwrap_or_else\(\|\| Default::default\(\)\); smelt_element \}\)\);',
  r'{ let smelt_items = items.borrow(); let smelt_a = \2; let smelt_b = \4; self.before(&smelt_items[smelt_a], &smelt_items[smelt_b]) };',s); assert n==3,n
s=sub(s,'self.0.borrow().cache.clone().get(smelt_call_arg_0)','self.0.borrow().cache.get(smelt_call_arg_0)'); s=sub(s,'self.0.borrow().cache.clone().set(','self.0.borrow().cache.set('); s=sub(s,'self.0.borrow().events.clone().pop()','self.0.borrow().events.pop()')
s=re.sub(r'(_smelt_tmp_\d+)\.borrow\(\)\.get\((\w+)\)\.cloned\(\)(\.unwrap_or_else\(\|\| smelt_throw_absent\("Cannot read properties of undefined \(reading \'push\'\)"\)\))',r'\1.borrow().get(\2)\3',s)
s=sub(s,'queue = _smelt_tmp_3.borrow()[_smelt_tmp_4].clone();\n    let _smelt_tmp_7: Option<Job> = queue.shift();','let _smelt_tmp_7: Option<Job> = _smelt_tmp_3.borrow()[_smelt_tmp_4].shift();')
out('c',s)
# --- d
i=s.index('    _smelt_tmp_26 = SmeltRecord::from([(smelt_text!("at")'); j=s.index('\n',s.index('let _ = _smelt_tmp_23.push({ let smelt_record_map = _smelt_tmp_26;',i))
NEW='Due(::std::rc::Rc::new(::std::cell::RefCell::new(DueInner { at: _smelt_tmp_24, order: __smelt_update_tmp, worker: worker.expect("a worker") })))'
d=s[:i]+'    let _ = _smelt_tmp_23.push('+NEW+');'+s[j:]
out('d',d)
# --- b: an event has one owner, the list of the heap
b=d.replace(NEW,'PDue { at: _smelt_tmp_24, order: __smelt_update_tmp, worker: worker.expect("a worker") }')
b=b.replace('\nimpl DueHeap {\n','''
struct PDue { at: f64, order: f64, worker: Worker }
#[derive(Clone, Debug, Default)]
struct PHeap(::std::rc::Rc<::std::cell::RefCell<Vec<PDue>>>);
impl ::std::fmt::Debug for PDue { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { f.write_str("PDue") } }
impl PHeap {
    fn before(a: &PDue, b: &PDue) -> bool { a.at < b.at || (a.at == b.at && a.order < b.order) }
    fn push(&self, event: PDue) { let mut items = self.0.borrow_mut(); items.push(event); let mut i = items.len() - 1; while i > 0 { let up = (i - 1) >> 1; if !Self::before(&items[i], &items[up]) { break; } items.swap(i, up); i = up; } }
    fn pop(&self) -> Option<PDue> { let mut items = self.0.borrow_mut(); if items.is_empty() { return None; } let first = items.swap_remove(0); let mut i = 0;
        loop { let mut least = i; let left = 2 * i + 1; if left < items.len() && Self::before(&items[left], &items[least]) { least = left; } if left + 1 < items.len() && Self::before(&items[left + 1], &items[least]) { least = left + 1; } if least == i { break; } items.swap(i, least); i = least; }
        Some(first) }
}
impl DueHeap {
''',1)
b=sub(b,'    events: DueHeap,\n','    events: DueHeap,\n    heap: PHeap,\n')
i=b.index('\nimpl Scheduler {\n'); h,t=b[:i],b[i:]; t=sub(t,'events: _smelt_tmp_12,','events: _smelt_tmp_12, heap: PHeap::default(),')
t=t.replace('borrow().events.clone()','borrow().heap.clone()').replace('borrow().events.pop()','borrow().heap.pop()').replace('_smelt_tmp_23: DueHeap','_smelt_tmp_23: PHeap').replace('Option<Due>','Option<PDue>').replace('_smelt_tmp_28: Due;','_smelt_tmp_28: PDue;').replace('_smelt_tmp_28.0.borrow().at;','_smelt_tmp_28.at;').replace('_smelt_tmp_28.0.borrow().worker','_smelt_tmp_28.worker')
b=h+t; out('b',b)
