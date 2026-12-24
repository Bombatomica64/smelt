interface Part { id: number; whole: Whole; }
interface Whole { name: string; part: Part; }
function read(value: any): string {
  try { const w = value as Whole; return `${w.part.id} ${w.part.whole.name} ${w.part.whole === w}`; }
  catch (e) { return "refused"; }
}
const good: any = { name: "w" }; good.part = { id: 1, whole: good };
console.log(read(good));
const late: any = { part: null }; late.part = { id: 2, whole: late };
late.name = "now";
console.log(read(late));
const p = late.part as Part; p.id = 8;
console.log(late.part.id, (late as Whole).part === p, p.whole === (late as Whole));
late.name = "again"; console.log(p.whole.name);
