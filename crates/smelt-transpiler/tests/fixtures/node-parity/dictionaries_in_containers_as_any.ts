// A dictionary or a list inside a list or a dictionary handed to `any` is the one the typed container holds.
export {};

{
  const box: { rows: (string | number)[][] } = { rows: [["a", 1]] };
  const row = box.rows[0];
  const bu: any = box;
  bu.rows[0][1] += 5;
  console.log(row, box, row === bu.rows[0]);
  const held: Record<string, (string | number)[]> = { x: ["k", 2] };
  const x = held.x;
  const hu: any = held;
  hu.x[1] += 1;
  console.log(x, held, x === hu.x);
  function bump(rows: any): void { rows[0][0] += 1; }
  const nums: number[][] = [[1]];
  const keep = nums[0];
  bump(nums);
  console.log(keep, nums, keep === nums[0]);
}

{
  const bags: Record<string, unknown>[] = [{ a: 1 }];
  const bag = bags[0];
  const la: any = bags;
  la[0].a += 1;
  la[0].b = [1];
  console.log(bag, bags, bag === la[0]);
  const nested: Record<string, Record<string, number>> = { x: { y: 1 } };
  const x = nested.x;
  const na: any = nested;
  na.x.y += 1;
  na.x.z = 3;
  console.log(x, nested, x === na.x);
}

{
  {
    const bags: Record<string, unknown>[] = [{ a: 1 }];
    const bag = bags[0];
    const la: any = bags;
    la[0].a += 1;
    la[0].b = [1];
    bag.c = "typed";
    console.log(bag, bags, la, bag === la[0]);
  }
  {
    const records: Record<string, number[]>[] = [{ r: [1] }];
    const record = records[0];
    const inner = record.r;
    const ra: any = records;
    ra[0].r[0] += 1;
    ra[0].extra = [5];
    ra[0].extra.push(6);
    delete ra[0].r;
    console.log(record, inner, records, record === ra[0], "r" in record);
  }
  {
    const nested: Record<string, Record<string, number>> = { x: { y: 1 } };
    const x = nested.x;
    const na: any = nested;
    na.x.y += 1;
    na.x.z = 3;
    console.log(x, nested, x === na.x);
  }
  {
    const byName = new Map<string, Record<string, number>>([["a", { n: 1 }]]);
    const held = byName.get("a");
    const ma: any = byName;
    ma.get("a").m = 2;
    ma.get("a").n++;
    ma.set("b", ma.get("a"));
    ma.get("b").k = 4;
    console.log(held, byName, held === ma.get("b"), held === byName.get("b"));
  }
  {
    const bump = (counts: Record<string, number>, key: string): number => (counts[key] = (counts[key] ?? 0) + 1);
    const all: Record<string, number>[] = [{ a: 1 }];
    const first = all[0];
    const loose: any = all;
    console.log(bump(loose[0], "a"), bump(loose[0], "b"));
    const back = loose[0] as Record<string, number>;
    back.c = 9;
    loose.push(loose[0]);
    loose[1].d = 7;
    console.log(first, all, back === first, all[0] === all[1]);
  }
}
