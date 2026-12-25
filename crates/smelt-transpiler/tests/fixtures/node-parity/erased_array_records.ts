// Two records of one content in an erased array that typed code rewrites: which is which.
type Rec = { a: number };
const NAMES = ['reverse', 'sort', 'push', 'pop', 'shift', 'unshift', 'splice', 'index', 'field', 'erasedPush', 'swap'];
function run(codes: number[]): string {
  const first: any = { a: 1 };
  const second: any = { a: 1 };
  const o: any = { xs: [first, second] };
  const l: Rec[] = o.xs;
  for (const code of codes) {
    if (code === 0) l.reverse();
    else if (code === 1) l.sort((x, y) => x.a - y.a);
    else if (code === 2) l.push({ a: 1 });
    else if (code === 3) l.pop();
    else if (code === 4) l.shift();
    else if (code === 5) l.unshift({ a: 1 });
    else if (code === 6) l.splice(0, 1);
    else if (code === 7) { if (l.length > 1) l[1] = { a: 1 }; }
    else if (code === 8) { if (l.length > 0) l[0].a = 7; }
    else if (code === 9) o.xs.push({ a: 1 });
    else if (l.length > 1) { const t = l[0]; l[0] = l[1]; l[1] = t; }
  }
  const xs: any = o.xs;
  return 'n=' + xs.length + ' l=' + l.length + ' first@' + xs.indexOf(first) + ' second@' + xs.indexOf(second)
    + ' first.a=' + first.a + ' second.a=' + second.a + ' o=' + JSON.stringify(xs) + ' typed=' + JSON.stringify(l);
}

// The same for a record no typed code changes, whose fields the erased side writes.
interface Fixed { readonly a: number }
const FIXED_NAMES = ['reverse', 'sort', 'push', 'pop', 'shift', 'unshift', 'splice', 'index', 'erasedField', 'erasedPush', 'swap'];
function runFixed(codes: number[]): string {
  const first: any = { a: 1 };
  const second: any = { a: 1 };
  const o: any = { xs: [first, second] };
  const l: Fixed[] = o.xs;
  for (const code of codes) {
    if (code === 0) l.reverse();
    else if (code === 1) l.sort((x, y) => y.a - x.a);
    else if (code === 2) l.push({ a: 1 });
    else if (code === 3) l.pop();
    else if (code === 4) l.shift();
    else if (code === 5) l.unshift({ a: 1 });
    else if (code === 6) l.splice(0, 1);
    else if (code === 7) { if (l.length > 1) l[1] = { a: 1 }; }
    else if (code === 8) { if (o.xs.length > 0) o.xs[0].a = 7; }
    else if (code === 9) o.xs.push({ a: 1 });
    else if (l.length > 1) { const t = l[0]; l[0] = l[1]; l[1] = t; }
  }
  const xs: any = o.xs;
  return 'n=' + xs.length + ' l=' + l.length + ' first@' + xs.indexOf(first) + ' second@' + xs.indexOf(second)
    + ' first.a=' + first.a + ' second.a=' + second.a + ' o=' + JSON.stringify(xs) + ' typed=' + JSON.stringify(l);
}

const steps: [string[], (codes: number[]) => string][] = [[NAMES, run], [FIXED_NAMES, runFixed]];
for (const [names, go] of steps) {
  for (let i = 0; i < names.length; i++) {
    console.log(names[i], '|', go([i]));
    for (let j = 0; j < names.length; j++) console.log(names[i] + ',' + names[j], '|', go([i, j]));
  }
  console.log('unshift,erasedPush,field |', go([5, 9, 8]));
  console.log('pop,push,sort |', go([3, 2, 1]));
}
