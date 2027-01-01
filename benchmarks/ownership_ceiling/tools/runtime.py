# runtime.py <new kind> <from kind> <program>...: changes of the runtime that need no proof. Kind q has the first two, every other kind has all.
# q: a Map with at most 8 entries is searched from the front and has no hash index; a copy of a Map does not test its keys for internal marker names.
import os,re,shutil,sys
# Text: a whole number is written as an integer, JSON text and UTF-16 are made from runs of plain characters and not one character at a time.
H=os.path.expanduser('~/scratch/ownership-ceiling/'); new,old=sys.argv[1:3]
def text(s):
    s=sub(s,'    ::ryu_js::Buffer::new().format(value).to_owned()\n}\n\n/// `console.log`','    let whole = value as i64;\n    if whole as f64 == value && whole.unsigned_abs() < 1 << 53 { return whole.to_string(); }\n    ::ryu_js::Buffer::new().format(value).to_owned()\n}\n\n/// `console.log`')
    if 'fn smelt_json_quote(' in s:
        i=s.index('fn smelt_json_quote('); j=s.index('        let unit = units[index];',i)
        s=s[:j]+'''        let mut plain = [0_u8; 64];
        let run = units[index..].iter().zip(&mut plain).take_while(|(unit, _)| matches!(**unit, 0x20 | 0x21 | 0x23..=0x5b | 0x5d..=0x7e)).map(|(unit, byte)| *byte = *unit as u8).count();
        if run > 0 { out.push_str(::std::str::from_utf8(&plain[..run]).unwrap_or_default()); index += run; continue; }
'''+s[j:]
    return sub(s,'        Self::from(text.encode_utf16().collect::<Vec<u16>>())\n    }','''        let mut units: Vec<u16> = Vec::new();
        for piece in text.as_bytes().chunk_by(|left, right| left.is_ascii() == right.is_ascii()) {
            if piece[0].is_ascii() { units.extend(piece.iter().map(|byte| u16::from(*byte))); } else { units.extend(::std::str::from_utf8(piece).unwrap_or_default().encode_utf16()); }
        }
        Self::from(units)
    }''')
def sub(s,a,b,n=1):
    assert s.count(a)==n,(s.count(a),a[:140]); return s.replace(a,b)
for p in sys.argv[3:]:
    base=f'{H}b/m/{old}-{p}/'; d=f'{H}b/m/{new}-{p}/'; shutil.rmtree(d,ignore_errors=True); shutil.copytree(base,d)
    t=open(d+'Cargo.toml').read(); open(d+'Cargo.toml','w').write(t.replace(f'{old}-{p}',f'{new}-{p}')); s=open(d+'src/main.rs').read()
    i=s.index('enum SmeltMapIndex {'); h,t=s[:i],s[i:]; j=t.index('\nimpl<K, V> Default for SmeltJsMap<K, V>'); t,z=t[:j],t[j:]
    t=sub(t,'    Consecutive(i32),\n','    Consecutive(i32),\n    Small,\n')
    t=t.replace('SmeltMapIndex::General(SmeltJsSlotIndex::new())','SmeltMapIndex::Small')
    t=sub(t,'    fn hash_of(key: &K) -> Option<u64> { key.key_hash() }\n','''    fn hash_of(key: &K) -> Option<u64> { key.key_hash() }
    fn hash_for(&self, key: &K) -> Option<u64> { if matches!(self.index, SmeltMapIndex::General(_)) { key.key_hash() } else { None } }
''')
    t=sub(t,'            let hash = Self::hash_of(&key);\n','            let hash = store.hash_for(&key);\n')
    t=sub(t,'        match &self.index {\n            SmeltMapIndex::General','        match &self.index {\n            SmeltMapIndex::Small => (0..self.entries.slot_count()).find(|slot| self.entries.get(*slot).is_some_and(|entry| entry.0.same_key(key))),\n            SmeltMapIndex::General')
    t=sub(t,'if matches!(self.index, SmeltMapIndex::Consecutive(_)) {','if !matches!(self.index, SmeltMapIndex::General(_)) {')
    # the entries of a small map can have holes: number them by slot
    t=sub(t,'for (slot, (key, _)) in self.entries.iter().enumerate() {\n                index.remember(slot, key.key_hash());','for slot in 0..self.entries.slot_count() {\n                if let Some((key, _)) = self.entries.get(slot) { index.remember(slot, key.key_hash()); }')
    t=sub(t,'''        self.general_index().forget(slot, hash);
''','''        if matches!(self.index, SmeltMapIndex::Small) { return self.entries.take(slot).0.1; }
        let hash = if matches!(self.index, SmeltMapIndex::General(_)) { hash } else { self.entries.get(slot).and_then(|(key, _)| key.key_hash()) };
        self.general_index().forget(slot, hash);
''')
    t=sub(t,'            self.general_index().remember(slot, hash);\n        }\n        self.entries.push','''            if slot >= 8 || matches!(self.index, SmeltMapIndex::General(_)) { let hash = key.key_hash(); self.general_index().remember(slot, hash); } else { self.index = SmeltMapIndex::Small; }
        }
        self.entries.push''')
    t=re.sub(r'let hash = SmeltJsMapStore::<K, V>::hash_of\((&?key)\); self\.store\.borrow\(\)\.position\(key, hash\)',r'let store = self.store.borrow(); store.position(key, store.hash_for(key))',t)
    t=re.sub(r'let hash = SmeltJsMapStore::<K, V>::hash_of\((&?key)\); let (mut )?store = (self\.store\.borrow(?:_mut)?\(\));',r'let \2store = \3; let hash = store.hash_for(\1);',t)
    t=sub(t,'        let hash = SmeltJsMapStore::<K, V>::hash_of(&key);\n        let slot = { let mut store = self.store.borrow_mut();','        let slot = { let mut store = self.store.borrow_mut(); let hash = store.hash_for(&key);')
    print(p,t.count('::hash_of('),z.count('SmeltJsMapStore::<K, V>::hash_of('))
    s=h+t+z
    s,n=re.subn(r'\.filter\(\|\(smelt_key, _\)\| !smelt_key\.starts_with\("__smelt_symbol"\)[^|]*?\|\|?[^|]*?smelt_key != "__smelt_call"\)|\.filter\(\|\(smelt_key, _\)\| !smelt_key\.starts_with\("__smelt_symbol"\).*?smelt_key != "__smelt_call"\)','',s); print('filters',n)
    if new!='q': s=text(s)
    open(d+'src/main.rs','w').write(s)
