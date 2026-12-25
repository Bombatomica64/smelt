p='crates/smelt-frontend-ts/src/lowering/narrowing/instanceof_guards.rs'
s=open(p).read()
a='        let name = self.tested_class(class_name)?;\n'
assert a in s
s=s.replace(a,'        let traced = self.tested_class(class_name);\n        eprintln!("TRACE tested {class_name} item {:?} -> {traced:?} held {:?}", self.classes.item(class_name), self.ctx.krate.types.get(held));\n        let name = traced?;\n')
a='        let has_all = required.into_iter().all('
assert a in s
s=s.replace(a,'        eprintln!("TRACE required {required:?} spelled {:?}", self.ctx.declared_class_members.get(&class));\n'+a)
open(p,'w').write(s)
p='crates/smelt-frontend-ts/src/lowering/checker_types.rs'
s=open(p).read()
a='        let is_clean = self.ctx.krate.erasures.len() == records;\n        self.ctx.krate.erasures.truncate(records);\n        match lowered {'
assert s.count(a)==1
s=s.replace(a,'        eprintln!("TRACE read {:?} lowered {:?} new {:?}", facts.types.get(id), lowered.map(|t| self.ctx.krate.types.get(t).cloned()), self.ctx.krate.erasures.get(records..));\n'+a)
open(p,'w').write(s)
