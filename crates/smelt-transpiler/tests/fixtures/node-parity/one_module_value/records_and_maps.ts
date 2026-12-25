const seen = { list: [] as string[], count: 0 };
const api = { add: (s: string) => { seen.list.push(s); seen.count++; }, all: () => seen };
function use(s: string) { api.add(s); return api.all(); }
use('x').list.push('y');
api.add('z');
console.log(JSON.stringify(seen), api.all() === seen, use('w') === seen, api.add === api.add);
const m = new Map<string, number[]>([['a', [1]]]);
const by = { get: (k: string) => m.get(k)!, map: () => m };
function grow() { by.get('a').push(2); by.map().set('b', [9]); }
grow();
console.log(m.get('a')!.length, m.size, by.map() === m);
