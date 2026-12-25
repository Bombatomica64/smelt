"""same.py <library>: generate it with bins/base and bins/mine, list what differs. Run in the code checkout."""
import importlib.util, shutil, sys
from pathlib import Path
spec = importlib.util.spec_from_file_location('ci', 'scripts/ci_corpus.py'); ci = importlib.util.module_from_spec(spec); spec.loader.exec_module(ci)
lib = sys.argv[1]; out = []
for who in ('base', 'mine'):
    Path('target/debug').mkdir(parents=True, exist_ok=True); shutil.copy(f'bins/{who}/smelt', ci.SMELT); Path(ci.SMELT).chmod(0o755)
    dist = ci.clone(lib) / 'dist-smelt'; shutil.rmtree(dist, ignore_errors=True); ci.generate(lib); out.append(ci.generated_files(dist))
found = ci.compare(*out)
import difflib
for path in found['changed'][:3]:
    a, b = (o[path].decode(errors='replace').splitlines() for o in out)
    print(path, *[line[:300] for line in list(difflib.unified_diff(a, b, lineterm='', n=0))[:60]], sep='\n')
Path('diffs').mkdir(exist_ok=True)
with open(f'diffs/{lib}.diff', 'w') as full:
    for path in found['changed']:
        a, b = (o[path].decode(errors='replace').splitlines() for o in out)
        full.write('\n'.join(difflib.unified_diff(a, b, f'a/{path}', f'b/{path}', lineterm='', n=0)) + '\n')
import json
def erased(node):
    if isinstance(node, dict): return (node.get('erased') if isinstance(node.get('erased'), int) else 0) + sum(erased(v) for v in node.values())
    return sum(erased(v) for v in node) if isinstance(node, list) else 0
print('ERASED', lib, [sum(erased(json.loads(t)) for p, t in o.items() if str(p).endswith('smelt-typedness.json')) for o in out])
rust = [[t for p, t in o.items() if str(p).endswith('.rs')] for o in out]
print('LINES', lib, [sum(t.count(b'\n') for t in o) for o in rust])
print('FORMATTERS', lib, [sum(b'fn smelt_console_format' in t for t in o) for o in rust], 'CALLS', [sum(t.count(b'smelt_console_format(false') + t.count(b'smelt_console_format(true') for t in o) for o in rust])
import re
def views(kind): return [sum(len(re.findall(rb'^' + kind + rb' \w+SmeltView\b', t, re.M)) for t in o) for o in rust]
print('VIEWS', lib, 'enum', views(b'enum'), 'trait', views(b'trait'))
print('RESULT', lib, len(out[0]), 'files', {k: len(v) for k, v in found.items()})
sys.exit(any(found.values()))
