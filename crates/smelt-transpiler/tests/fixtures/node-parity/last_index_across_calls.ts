// `lastIndex` read before and after calls that match. Nothing here assigns it:
// an assignment anywhere would already keep every read of it in place.
const re = /a/g;
function hit(s: string) { return re.test(s); }
console.log(hit('aa'), re.lastIndex, hit('aa'), re.lastIndex, hit('aa'), re.lastIndex);
const again = /a/g;
function get() { return again; }
const hitAgain = (s: string) => again.test(s);
console.log(hitAgain('aa'), again.lastIndex, get() === again, get().lastIndex);
console.log(get().lastIndex, again.test('aa'), hitAgain('aa'), get().test('aa'));
const third = /a/g;
function hitThird(s: string) { return third.test(s); }
const first = third.lastIndex;
hitThird('aa');
console.log(first, third.lastIndex);
const local = /b/g;
console.log(local.test('bb'), local.lastIndex, local.test('bb'), local.lastIndex);
const d = [1];
console.log(d.length, d.push(2), d.length, d.pop(), d.length);
const m = new Map<string, number>();
console.log(m.size, m.set('a', 1).size, m.size);
