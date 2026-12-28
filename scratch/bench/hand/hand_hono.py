import pathlib,re,sys
d=pathlib.Path(sys.argv[1])
def cnt(): return sum(len(re.findall(r'\.clone\(\)',x.read_text())) for x in d.glob('*.rs'))
n0=cnt(); t=(d/'main.rs').read_text(); i=t.index('fn main()'); h,t=t[:i],t[i:]
def s(p,q,n=1):
    global t
    m=t.count(p); assert (m if n is None else m==n),(p[:90],m); t=t.replace(p,q)
# method, node and parameters handed down by reference
s('node_1: Node<T>, method: JsString, node_params: SmeltRecord<JsString, JsString>','node_1: &Node<T>, method: &JsString, node_params: &SmeltRecord<JsString, JsString>')
j=t.index('fn _push_handler_sets'); k=t.index('fn search(&self'); b=t[j:k]
b=b.replace('m.clone().get(&method)','m.get(method)'); b=re.sub(r'\bnode_params\.get\(&key\)','node_params.get(&key)',b); t=t[:j]+b+t[k:]
t=re.sub(r'(self\._push_handler_sets\(&mut handler_sets, )(child\.clone\(\)|_smelt_tmp_\d+(?:\.expect\("[^"]*"\))?), method\.clone\(\), ',lambda m:m[1]+'&'+m[2].replace('.clone()','')+', &method, ',t)
t=re.sub(r'(&method, )\{ let smelt_field = node_1\.0\.borrow\(\)\._params\.clone\(\); smelt_field \}',r'\1&node_1.0.borrow()._params',t)
t=re.sub(r'(&method, )params(\.clone\(\))?\.shared_object',r'\1&params.shared_object',t)
# second names
s('let cur_node: Node<T> = self.clone();\n    let mut cur_nodes: SmeltList<Node<T>> = SmeltList::from({ let smelt_list_items: Vec<Node<T>> = vec![cur_node.clone()]','let mut cur_nodes: SmeltList<Node<T>> = SmeltList::from({ let smelt_list_items: Vec<Node<T>> = vec![self.clone()]')
s('split_path(path.clone())','split_path(&path)',None)
s('_children.clone().get(','_children.get(',None)
s('pattern.clone().into_smelt_unknown().js_strict_eq(&SmeltUnknown::String("*".into()))','matches!(&pattern, SmeltUnion5::M0(smelt_text) if *smelt_text == "*")')
s('name = _smelt_tmp_94.1.clone();\n    matcher = _smelt_tmp_94.2.clone();','name = _smelt_tmp_94.1;\n    matcher = _smelt_tmp_94.2;')
s('part.clone().starts_with(','part.starts_with(',None)
s('part = parts[i].clone();','let part = &parts[i];'); t=t.replace('    let mut part: JsString;\n','')
j=t.index('fn search(&self'); b=t[j:]; e=b.index('_smelt_tmp_171 = (_smelt_tmp_170,)'); b,c=b[:e],b[e:]
b=b.replace('.get(&part)','.get(part)').replace('.test(&part)','.test(part)').replace('part != ""','*part != ""').replace('_smelt_tmp_69 = node_1.0.borrow()._patterns.clone();','_smelt_tmp_69 = node_1.0.borrow()._patterns.clone();')
b=b.replace('closure_arg_0: SmeltRecordc85ce5968cc5bffb<T>','closure_arg_0: &SmeltRecordc85ce5968cc5bffb<T>').replace('closure_arg_1: SmeltRecordc85ce5968cc5bffb<T>','closure_arg_1: &SmeltRecordc85ce5968cc5bffb<T>').replace('(smelt_callback)(smelt_item.clone(),','(smelt_callback)(smelt_item,').replace('(smelt_comparator)(smelt_left.clone(), smelt_right.clone())','(smelt_comparator)(smelt_left, smelt_right)').replace('dyn Fn(SmeltRecordc85ce5968cc5bffb<T>,','dyn Fn(&SmeltRecordc85ce5968cc5bffb<T>,')
t=t[:j]+b+c
t=t.replace('smelt_receiver._push_handler_sets(','smelt_receiver._push_handler_sets_owned(')
s('    fn _push_handler_sets(&self','    fn _push_handler_sets_owned(&self, handler_sets: &mut SmeltList<SmeltRecordc85ce5968cc5bffb<T>>, node_1: Node<T>, method: JsString, node_params: SmeltRecord<JsString, JsString>, params: Option<SmeltRecord<JsString, JsString>>) { self._push_handler_sets(handler_sets, &node_1, &method, &node_params, params) }\n    fn _push_handler_sets(&self')
(d/'main.rs').write_text(h+t)
u=(d/'url.rs').read_text(); p='fn split_path(path: JsString)'; assert p in u; u=u.replace(p,'fn split_path(path: &JsString)'); u=re.sub(r'\bsplit_path\((?!path: )(\w+(?:\.\w+)*)\)',lambda m:'split_path(&'+m[1]+')',u)
(d/'url.rs').write_text(u); print('clones',n0,'->',cnt())
