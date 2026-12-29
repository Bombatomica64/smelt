declare global { var count: number; var greet: (name: string) => string; }
let asked = 0;
function ask(): boolean { asked += 1; return false; }
console.log(ask() && count > 1, asked, typeof count, "count" in globalThis);
try { console.log(greet("a")); } catch (e) { console.log(e instanceof ReferenceError, String(e)); }
const later = (): number => count;
try { later(); } catch (e) { console.log(String(e)); }
globalThis.count = 4;
globalThis.greet = (name) => `hi ${name}`;
console.log(later(), count, greet("b"));
export {};
