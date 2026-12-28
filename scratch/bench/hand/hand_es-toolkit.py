import pathlib,re,sys
d=pathlib.Path(sys.argv[1]); SU='SmeltUnknown'
def rd(f): return (d/f).read_text()
def wr(f,t): (d/f).write_text(t)
def ed(f,*R):
    t=rd(f)
    for a,b,*n in R:
        c=t.count(a); assert c==(n[0] if n else 1),(f,a[:90],c); t=t.replace(a,b)
    wr(f,t)
def cnt(): return sum(len(re.findall(r'\.clone\(\)',x.read_text())) for x in d.glob('*.rs'))
n0=cnt()
R='''#[inline] fn smelt_property_key_ref(value: &SmeltUnknown) -> String { match value { SmeltUnknown::String(value) => value.to_string(), other => smelt_property_key(other.clone()) } }
#[inline] fn smelt_index_key_ref(value: &SmeltUnknown, key: &SmeltUnknown) -> SmeltUnknown { match key { SmeltUnknown::Number(index) => smelt_index_number(value, *index), key => smelt_get_unknown_field(value, &smelt_property_key_ref(key)) } }
'''
t=rd('main.rs'); i=t.index('fn main()'); t=t[:i]+R+t[i:]; t=t.replace('    fn insert(&mut self, key: K, value: V) -> Option<V> { let hash = key.js_key_hash(); let mut store','    fn insert(&self, key: K, value: V) -> Option<V> { let hash = key.js_key_hash(); let mut store'); wr('main.rs',t)
# values only looked at: the rank, the tag, the symbols, the primitive test
t=rd('compareValues.rs'); g='<Any0: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + \'static>(value: Any0)'
assert g in t; t=t.replace(g,'(value: &SmeltUnknown)').replace('(value.clone()).smelt_into_shared_unknown()','value').replace('(value).smelt_into_shared_unknown()','value').replace('nullish_rank(a.clone())','nullish_rank(&a)').replace('nullish_rank(b.clone())','nullish_rank(&b)'); wr('compareValues.rs',t)
ed('orderBy.rs',('smelt_index_key(closure_arg_0, criterion.clone())','smelt_index_key_ref(closure_arg_0, &criterion)'),('smelt_index_key(closure_arg_1, criterion)','smelt_index_key_ref(closure_arg_1, &criterion)'))
ed('isPrimitive.rs',('(value: SmeltUnknown)','(value: &SmeltUnknown)'),('match &value','match value',2))
ed('getSymbols.rs',('(object: SmeltUnknown)','(object: &SmeltUnknown)'),('let object = object.clone();','let object = object;',2),('&(object)','object',2))
t=rd('getSymbols.rs'); t=re.sub(r'\{ let smelt_cc_captures = [^\n]*?smelt_cc_closure\(smelt_cc_captures, (::std::rc::Rc::new\(\{)',r'(\1',t); t=t.replace('})) };\n','}));\n').replace('})) }; let smelt_array','})); let smelt_array')
t=t.replace('match (object.clone()).into_smelt_unknown() { SmeltUnknown::Object(smelt_value) => smelt_value.smelt_shared_record(),','match object { SmeltUnknown::Object(smelt_value) => smelt_value.clone().smelt_shared_record(),').replace('=> smelt_function_record(smelt_value)','=> smelt_function_record(smelt_value.clone())'); wr('getSymbols.rs',t)
g='<T: Clone + Default + IntoSmeltUnknown + SmeltFromUnknown + \'static>(value: T)'
t=rd('getTag.rs'); assert g in t; t=t.replace(g,'(value: &SmeltUnknown)').replace('(value.clone()).smelt_into_shared_unknown()','value').replace('&(value).smelt_into_shared_unknown()','value').replace('(value).smelt_into_shared_unknown()','value').replace('let _smelt_tmp_1: T = Default::default();',''); wr('getTag.rs',t)
# isEqualWith
t=rd('isEqualWith.rs'); t=re.sub(r'get_(tag|symbols)\((\w+)\.clone\(\)\)',r'get_\1(&\2)',t); t=re.sub(r'smelt_index_key\((&\w+), prop_key\.clone\(\)\)',r'smelt_index_key_ref(\1, &prop_key)',t); t=t.replace('smelt_property_key(prop_key.clone())','smelt_property_key_ref(&prop_key)'); wr('isEqualWith.rs',t)
# cloneDeepWith: the object, the stack and the callback go down by reference
t=rd('cloneDeepWith.rs')
F='::std::rc::Rc<dyn Fn(&SmeltUnknown, Option<SmeltUnion20>, &SmeltUnknown, SmeltJsMap<SmeltUnknown, SmeltUnknown>) -> SmeltUnknown>'
i=t.index('pub(crate) fn clone_deep_with_impl'); j=t.index('pub(crate) fn copy_properties'); k=t.index('pub(crate) fn is_cloneable_object')
h,a,b,c=t[:i],t[i:j],t[j:k],t[k:]
def s(x,p,q,n=None):
    m=x.count(p); assert m and (n is None or m==n),(p[:80],m); return x.replace(p,q)
h=s(h,'clone_deep_with_impl(obj.clone(), None::<Option<SmeltUnion20>>, obj.clone(), _smelt_tmp_2, Some(clone_value.clone()))','clone_deep_with_impl(&obj, None::<Option<SmeltUnion20>>, &obj, &_smelt_tmp_2, Some(&clone_value))')
a=s(a,'value_to_clone: SmeltUnknown','value_to_clone: &SmeltUnknown'); a=s(a,'object_to_clone: SmeltUnknown, mut stack: SmeltJsMap<SmeltUnknown, SmeltUnknown>, clone_value: Option<'+F+'>','object_to_clone: &SmeltUnknown, stack: &SmeltJsMap<SmeltUnknown, SmeltUnknown>, clone_value: Option<&'+F+'>')
a=s(a,'clone_value.clone().map(','clone_value.map('); a=s(a,'&object_to_clone, stack.clone()))','object_to_clone, stack.clone()))'); a=s(a,'(smelt_function)(&value_to_clone','(smelt_function)(value_to_clone')
a=s(a,'is_primitive(value_to_clone.clone())','is_primitive(value_to_clone)'); a=s(a,'_smelt_tmp_29 = value_to_clone;','_smelt_tmp_29 = value_to_clone.clone();'); a=s(a,'return Ok(value_to_clone);','return Ok(value_to_clone.clone());')
a=re.sub(r'(contains_key|get)\(&value_to_clone\)',r'\1(value_to_clone)',a)
a=re.sub(r'(_smelt_tmp_(?:39|42) = Into::<SmeltList<_>>::into\()(\{ let smelt_src = value_to_clone\.clone\(\)[^\n]*)\);\n',r'\1if let SmeltUnknown::Array(smelt_values) = value_to_clone { SmeltList::with_storage(smelt_values.id(), smelt_values.storage()) } else \2);\n',a)
a=a.replace('match &value_to_clone','match value_to_clone').replace('(&value_to_clone','(value_to_clone').replace('is_cloneable_object(value_to_clone.clone())','is_cloneable_object(value_to_clone)')
a=a.replace('smelt_structured_clone(value_to_clone.clone())','smelt_structured_clone(value_to_clone)')
a=re.sub(r'matches!\(value_to_clone\.clone\(\), ',r'matches!(value_to_clone, ',a)
a=re.sub(r'(smelt_from_unknown\(|let smelt_src = |let smelt_slice_value = )value_to_clone([;).])(?!clone)',r'\1value_to_clone.clone()\2',a)
a=s(a,'object_to_clone.clone(), stack.clone(), clone_value.clone())','object_to_clone, stack, clone_value)')
a=s(a,'Some(object_to_clone), Some(stack), clone_value.map(|smelt_value| smelt_value))','Some(object_to_clone), Some(stack), clone_value)')
a=s(a,'clone_deep_with_impl(({ let smelt_element','clone_deep_with_impl(&({ let smelt_element'); a=s(a,'clone_deep_with_impl(value,','clone_deep_with_impl(&value,'); a=s(a,'clone_deep_with_impl(value_1,','clone_deep_with_impl(&value_1,'); a=s(a,'clone_deep_with_impl(smelt_index_number','clone_deep_with_impl(&smelt_index_number')
a=re.sub(r'copy_properties\((\w+)\.clone\(\)(\.into_smelt_unknown\(\))?, (_smelt_tmp_\d+\.into_smelt_unknown\(\))',r'copy_properties(\1.clone()\2, &\3',a)
b=s(b,'source: SmeltUnknown, object_to_clone: Option<SmeltUnknown>, stack: Option<SmeltJsMap<SmeltUnknown, SmeltUnknown>>, clone_value: Option<'+F+'>','source: &SmeltUnknown, object_to_clone: Option<&SmeltUnknown>, stack: Option<&SmeltJsMap<SmeltUnknown, SmeltUnknown>>, clone_value: Option<&'+F+'>')
b=s(b,'object_to_clone.filter(|smelt_value| !smelt_unknown_is_undefined(smelt_value)).unwrap_or_else(|| target.clone())','object_to_clone.filter(|smelt_value| !smelt_unknown_is_undefined(smelt_value)).cloned().unwrap_or_else(|| target.clone())')
b=s(b,'get_symbols(source.clone())','get_symbols(source)')
b=s(b,'clone_deep_with_impl(smelt_index_key(&source, key.clone())','clone_deep_with_impl(&smelt_index_key_ref(source, &key)')
b=s(b,'object_to_clone_1.clone(), stack.clone().unwrap_or_else(|| SmeltJsMap::new()), clone_value.clone().map(|smelt_value| smelt_value))','&object_to_clone_1, stack.unwrap_or(&SmeltJsMap::new()), clone_value)')
b=re.sub(r'(_smelt_tmp_(?:20|24) = )match key\.clone\(\) \{ SmeltUnknown::String\(smelt_value\) => smelt_value, ([^\n]*);\n',r'\1if let SmeltUnknown::String(smelt_value) = &key { smelt_value.clone() } else { match key.clone() { SmeltUnknown::String(smelt_value) => smelt_value, \2 };\n',b)
b=re.sub(r'match \((target|source)\.clone\(\)\)\.into_smelt_unknown\(\) \{ SmeltUnknown::Object\(smelt_value\) => smelt_value\.smelt_shared_record\(\),',lambda m:'match (%s).clone() { SmeltUnknown::Object(smelt_value) => smelt_value.smelt_shared_record(),'%m[1],b)
c=s(c,'(object: SmeltUnknown)','(object: &SmeltUnknown)')
wr('cloneDeepWith.rs',h+a+b+c)
ed('cloneDeep.rs',('clone_deep_with_impl((obj.clone()).smelt_into_shared_unknown(), None::<Option<SmeltUnion20>>, (obj.clone()).smelt_into_shared_unknown(), _smelt_tmp_1, None::<'+F+'>)','{ let smelt_whole = (obj).smelt_into_shared_unknown(); clone_deep_with_impl(&smelt_whole, None::<Option<SmeltUnion20>>, &smelt_whole, &_smelt_tmp_1, None) }'))
print('clones',n0,'->',cnt())
