// A tuple a program writes is the same array as the untyped one it was read from,
// each element at the type of its place.
function run(): void {
  const o: any = { two: [[], []], pair: [1, 'a'], rows: [[1, 'x'], [2, 'y']], groups: { k: [[], ['s']] } };
  const two = o.two as [number[], string[]];
  two[0].push(1); two[1].push('b'); o.two[0].push(2); o.two[1].push('c');
  console.log(two[0].length, two[1].length, two[1].join('+'), JSON.stringify(o.two));
  two[0] = [9]; o.two[1] = [];
  two[1].push('d'); o.two[0].push(8);
  console.log(JSON.stringify(two), JSON.stringify(o.two), two[0].length + 1, two[1][0]);
  const pair = o.pair as [number, string];
  pair[0] = 5; o.pair[1] = 'z';
  console.log(pair[0], pair[1], JSON.stringify(o.pair));
  const rows = o.rows as [number, string][];
  rows[0][0] = 7; o.rows[1][1] = 'w'; rows.push([3, 'n']); o.rows[2][0] = 4;
  console.log(JSON.stringify(rows), JSON.stringify(o.rows), rows[2][0]);
  const g = o.groups as Record<string, [number[], string[]]>;
  g.k[0].push(3); o.groups.k[1].push('t'); g.k[1].push('u');
  console.log(JSON.stringify(g), JSON.stringify(o.groups), g.k[1].join(''));
  const [first, second] = o.two as [number[], string[]];
  first.push(6); second.push('e'); console.log(JSON.stringify(o.two));
  // a tuple that is only compared
  console.log((o.pair as [number, string]).indexOf('z'), (o.two as [number[], string[]]).join('|'));
  // and a typed one that untyped code writes something else into
  const own: [number[], string[]] = [[], []]; own[0] = [1]; own[1] = [];
  const view: any = own; view[0] = 'odd'; own[1].push('f'); view[1].push('g');
  console.log(own[1].join('-'), JSON.stringify(view));
}
run();
