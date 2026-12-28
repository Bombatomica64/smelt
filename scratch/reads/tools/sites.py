#!/usr/bin/env python3
"""sites.py <crate> <out>: copy of a crate in which every clone2/cloned2 site counts its runs."""
import re, sys, shutil, pathlib
src, out = map(pathlib.Path, sys.argv[1:3])
shutil.rmtree(out, ignore_errors=True); shutil.copytree(src, out)
n = 0; names = []
for f in sorted((out/'src').glob('*.rs')):
    lines = f.read_text().split('\n'); text = []
    for i, line in enumerate(lines, 1):
        def sub(m):
            global n
            n += 1; names.append(f'{f.name}:{i} {line.strip()[:150]}')
            return f'.{m[1]}2_at({n-1})'
        if 'trait Clone' not in line and 'impl' not in line[:5]:
            line = re.sub(r'\.(clone|cloned)2\(\)', sub, line)
        line = line.replace('use crate::{Clone2, Cloned2};', 'use crate::{Clone3, Cloned3};')
        text.append(line)
    f.write_text('\n'.join(text))
m = out/'src'/'main.rs'; t = m.read_text()
t += f'''
pub static RUNS: [::std::sync::atomic::AtomicU64; {n}] = [const {{ ::std::sync::atomic::AtomicU64::new(0) }}; {n}];
pub fn hit(i: usize) {{ RUNS[i].fetch_add(1, ::std::sync::atomic::Ordering::Relaxed); }}
pub trait Clone3: Clone {{ fn clone2_at(&self, i: usize) -> Self {{ hit(i); self.clone() }} }}
impl<T: Clone> Clone3 for T {{}}
pub trait Cloned3 {{ type Out; fn cloned2_at(self, i: usize) -> Self::Out; }}
impl<T: Clone> Cloned3 for Option<&T> {{ type Out = Option<T>; fn cloned2_at(self, i: usize) -> Option<T> {{ hit(i); self.cloned() }} }}
impl Cloned3 for Option<SmeltUnknown> {{ type Out = Self; fn cloned2_at(self, i: usize) -> Self {{ hit(i); self }} }}
impl<'a, T: Clone> Cloned3 for ::std::slice::Iter<'a, T> {{ type Out = ::std::iter::Cloned<Self>; fn cloned2_at(self, i: usize) -> Self::Out {{ hit(i); self.cloned() }} }}
struct Report;
impl Drop for Report {{ fn drop(&mut self) {{ for (i, r) in RUNS.iter().enumerate() {{ eprintln!("SITE {{i}} {{}}", r.load(::std::sync::atomic::Ordering::Relaxed)); }} }} }}
'''
t = re.sub(r'(fn main\(\)[^\n]*\{)', r'\1 let _report = Report;', t, count=1)
m.write_text(t)
(out/'names').write_text('\n'.join(names))
