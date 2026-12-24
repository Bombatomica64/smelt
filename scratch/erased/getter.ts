interface Loop { id: number; me: Loop; }
const o: any = { id: 4, get me() { return this; } };
const l = o as Loop; console.log(l.me.me.id, l.me === l);
interface Rev { id: number; up?: Rev; kids: Rev[]; }
const parsed: any = JSON.parse('{"id":1,"kids":[{"id":2,"kids":[]},{"id":3,"kids":[]}]}');
for (const k of parsed.kids) k.up = parsed;
const t = parsed as Rev; console.log(t.kids.map(k => k.id * 10 + k.up!.id), t.kids[1].up === t, t.kids[0].up!.kids[1] === t.kids[1]);
