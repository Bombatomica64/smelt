interface Named { name: string }
class Tag { name: string; n = 0; constructor(name: string) { this.name = name; } bump(): number { this.n += 1; return this.n; } }
function label<T extends Named>(x: T): T { x.name = x.name + "!"; return x; }
function same<T extends Tag>(x: T): T { x.bump(); return x; }
const ada = { name: "ada", age: 3 }; const t = new Tag("t");
const wild: any = JSON.parse("{\"name\":\"w\"}"); const w: any = t;
console.log(label(ada).age, ada.name, same(t).n, label(t).n, t.name, label(wild).name, wild.name, same(w).n, t.n);
