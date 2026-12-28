import pathlib,re,sys
d=pathlib.Path(sys.argv[1])
def cnt(): return sum(len(re.findall(r'\.clone\(\)',x.read_text())) for x in d.glob('*.rs'))
n0=cnt(); t=(d/'pipe.rs').read_text()
def s(p,q,n=1):
    global t
    m=t.count(p); assert m==n,(p[:90],m); t=t.replace(p,q)
s('process_item(value, &mut accumulator, lazy_sequence.clone())','process_item(value, &mut accumulator, &lazy_sequence)')
s('process_item(sub_item, accumulator, _smelt_tmp_36)','process_item(sub_item, accumulator, &_smelt_tmp_36)')
m=re.search(r'fn process_item\((.*?)\) ->',t); print(m[1]); a=m[1].replace('lazy_sequence: SmeltList','lazy_sequence: &SmeltList'); assert a!=m[1]; t=t.replace(m[1],a)
s('    _smelt_tmp_25 = lazy_fn.clone();\n',''); s('smelt_call_erased(_smelt_tmp_25, Into::into(vec![current_item.clone(),','smelt_call_erased_ref(&lazy_fn, Into::into(vec![current_item.clone(),')
# a match that converts a union to look into it: on the union itself
arm='smelt_throw_union_arm("LazyMany | LazyNext", "LazyEmpty") };\n'
s('''    _smelt_tmp_28 = match lazy_result.clone() { SmeltUnion160::M1(value) => SmeltUnion418::M0(value), SmeltUnion160::M2(value) => SmeltUnion418::M1(value), SmeltUnion160::M0(_) => '''+arm+'''    _smelt_tmp_29 = (match &_smelt_tmp_28 { SmeltUnion418::M0(smelt_union_arm) => Some(smelt_union_arm.has_many.clone()), SmeltUnion418::M1(smelt_union_arm) => smelt_union_arm.has_many.clone() }).clone().unwrap_or(false);''',
 '''    _smelt_tmp_29 = (match &lazy_result { SmeltUnion160::M1(smelt_union_arm) => Some(smelt_union_arm.has_many.clone()), SmeltUnion160::M2(smelt_union_arm) => smelt_union_arm.has_many.clone(), SmeltUnion160::M0(_) => smelt_throw_union_arm("LazyMany | LazyNext", "LazyEmpty") }).unwrap_or(false);''')
s('''    _smelt_tmp_40 = match lazy_result.clone() { SmeltUnion160::M1(value) => SmeltUnion418::M0(value), SmeltUnion160::M2(value) => SmeltUnion418::M1(value), SmeltUnion160::M0(_) => '''+arm+'''    if match &_smelt_tmp_40 { SmeltUnion418::M0(smelt_union_arm) => smelt_union_arm.done.clone(), SmeltUnion418::M1(smelt_union_arm) => smelt_union_arm.done.clone() } {''',
 '''    if match &lazy_result { SmeltUnion160::M1(smelt_union_arm) => smelt_union_arm.done.clone(), SmeltUnion160::M2(smelt_union_arm) => smelt_union_arm.done.clone(), SmeltUnion160::M0(_) => smelt_throw_union_arm("LazyMany | LazyNext", "LazyEmpty") } {''')
for x in('25','28','40'): t=re.sub(r'(fn process_item.*?)    let mut _smelt_tmp_%s: [^\n]*\n'%x,r'\1',t,count=1,flags=re.S)
(d/'pipe.rs').write_text(t)
m=(d/'main.rs').read_text(); i=m.index('fn main()')
m=m[:i]+'#[inline] fn smelt_call_erased_ref(callee: &SmeltUnknown, args: Vec<SmeltUnknown>, name: &str) -> SmeltUnknown { if let SmeltUnknown::Function(f) = callee { return smelt_call_erased(SmeltUnknown::Function(f.clone()), args, name); } smelt_call_erased(callee.clone(), args, name) }\n'+m[i:]
(d/'main.rs').write_text(m); print('clones',n0,'->',cnt())
