# Hand edits of the generated api program, each step on top of the one before.
# m: no test for internal marker names when a Map is copied; c: array callbacks and the lists in `search` borrow the tickets, and live in the frame; j: `summary` and the answers are typed structs, not untyped records
import re,os,shutil
H=os.path.expanduser('~/scratch/ownership-ceiling/'); base=H+'b/m/nocc-api/'
S=open(base+'src/main.rs').read()
def sub(s,a,b,n=1):
    assert s.count(a)==n,(s.count(a),a[:140]); return s.replace(a,b)
def out(step,s):
    d=f'{H}b/m/{step}-api'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d); open(d+'/src/main.rs','w').write(s)
    t=open(d+'/Cargo.toml').read(); open(d+'/Cargo.toml','w').write(t.replace('nocc-api',step+'-api'))
m=sub(S,'''.filter(|(smelt_key, _)| !smelt_key.starts_with("__smelt_symbol") && !smelt_key.starts_with("__smelt_proto:") && !smelt_key.starts_with("__smelt_method:") && smelt_key != "__smelt_class" && smelt_key != "__smelt_call")''','')
out('m',m)
i=m.index('    let _smelt_tmp_10: SmeltList<Ticket> = Into'); j=m.index('\n    return _smelt_tmp_15;\n    }',i)
c=m[:i]+'''    let store = self.0.borrow(); let map = store.tickets.store.borrow();
    let mut found: Vec<&Ticket> = map.entries.iter().map(|(_, ticket)| ticket).filter(|ticket| { let ticket = ticket.0.borrow(); (state.is_none() || Some(&ticket.state) == state.as_ref()) && match &tag { None => true, Some(tag) => ticket.tags.borrow().iter().any(|item| item == tag) } }).collect();
    found.sort_by(|a, b| { let order = b.0.borrow().updated_at - a.0.borrow().updated_at; if order < 0.0 { std::cmp::Ordering::Less } else if order > 0.0 { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal } });
    found.truncate(limit as usize);
    let _smelt_tmp_15: SmeltList<Ticket> = Into::<SmeltList<_>>::into(found.into_iter().cloned().collect::<Vec<_>>());'''+m[j:]
i=c.index('    let _smelt_tmp_12: SmeltList<JsString> = Into'); j=c.index('\n    let _smelt_tmp_15: bool',i)
c=c[:i]+'''    let parts: Vec<JsString> = { let smelt_haystack = &path; smelt_haystack.split(smelt_text!("/"), usize::MAX) }.into_iter().filter(|part: &JsString| !part.is_empty()).collect();'''+c[j:]
st=re.search(r'struct SmeltJsMapStore<[^{]*\{.*?\n\}',S,re.S).group(0); print(st)
out('c',c)
# --- j
i=c.index('    _smelt_tmp_31 = Into::<SmeltList<_>>',c.index('    fn route(')); j=c.index('    let _smelt_tmp_33: ApiResponse',i); k=c.index('    return Ok(_smelt_tmp_33);',j)
J=c[:i]+'''    let body = { use ::std::fmt::Write as _; let mut out = String::new(); out.push_str("{\\"count\\":"); out.push_str(&smelt_number_to_string(_smelt_tmp_29)); out.push_str(",\\"items\\":[");
    for (index, ticket) in found.borrow().iter().enumerate() { let ticket = ticket.0.borrow(); if index > 0 { out.push(','); }
    out.push_str("{\\"id\\":"); smelt_json_quote(&ticket.id, &mut out); out.push_str(",\\"title\\":"); smelt_json_quote(&ticket.title, &mut out); out.push_str(",\\"state\\":"); smelt_json_quote(&ticket.state, &mut out); out.push_str(",\\"priority\\":"); smelt_json_quote(&ticket.priority, &mut out); out.push_str(",\\"tags\\":[");
    for (index, tag) in ticket.tags.borrow().iter().enumerate() { if index > 0 { out.push(','); } smelt_json_quote(tag, &mut out); }
    let _ = write!(out, "],\\"comments\\":{}}}", ticket.comments.borrow().len()); } out.push_str("]}"); JsString::from(out) };
    let _smelt_tmp_33: ApiResponse = ApiResponse(::std::rc::Rc::new(::std::cell::RefCell::new(ApiResponseInner { status: 200.0, body })));
'''+c[k:]
out('j',J)
# --- t: the state of a ticket is a small number, not a text
t=sub(J,'struct TicketInner {\n','struct TicketInner {\n    tag: u8,\n')
t=sub(t,'TicketInner { id: _smelt_tmp_7,','TicketInner { tag: 1, id: _smelt_tmp_7,')
t=sub(t,'    ticket.0.borrow_mut().state = _smelt_tmp_5.state.expect("optional value was absent after narrowing");\n','    { let state = _smelt_tmp_5.state.expect("optional value was absent after narrowing"); let mut held = ticket.0.borrow_mut(); held.tag = tag_of(&state); held.state = state; }\n')
t=sub(t,'let mut found: Vec<&Ticket> = ','let wanted = state.as_ref().map(tag_of); let mut found: Vec<&Ticket> = ')
t=sub(t,'(state.is_none() || Some(&ticket.state) == state.as_ref())','wanted.is_none_or(|wanted| wanted == ticket.tag)')
t+='\nfn tag_of(text: &JsString) -> u8 { if *text == "open" { 1 } else if *text == "doing" { 2 } else if *text == "done" { 3 } else { 4 } }\n'
out('t',t)
