interface Mixed { [key: string]: number | string | undefined; count: number }
function k(n: string): string { return n; }
function text(m: Mixed): string { const s: string = JSON.stringify(m.count); return s + "|" + s.length; }
const m: Mixed = { count: 1 };
function show(): void {
  console.log(JSON.stringify(m.count), JSON.stringify(m), "a" + JSON.stringify(m.count));
  try { console.log(text(m)); } catch (e) { console.log(e instanceof TypeError); }
  try { const s: string = JSON.stringify(m.count); console.log(s.length); } catch (e) { console.log(e instanceof TypeError); }
}
show(); m[k("count")] = "five"; show(); 
delete m[k("count")];
try { console.log(JSON.stringify(m.count)); console.log(text(m) === "x"); } catch (e) { console.log(false); }
