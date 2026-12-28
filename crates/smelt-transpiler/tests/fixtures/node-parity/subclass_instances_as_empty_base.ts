// An instance of a subclass read back as its base, which has no fields.
class Base { name() { return "base"; } }
class Derived extends Base { name() { return "derived"; } }
class Full extends Base { constructor(public x: number) { super(); } name() { return "full" + this.x; } }
class Bare {}
class Rich extends Bare { constructor(public y: number) { super(); } }
const d = new Derived(), f = new Full(2), b = new Base(), r = new Rich(3);
const box: any = { d, f, b, r };
const viaD: Base = box.d, viaF: Base = box.f, viaB: Base = box.b, viaR: Bare = box.r;
console.log(viaD instanceof Derived, viaD instanceof Full, viaD.name(), viaD === d);
console.log(viaF instanceof Full, viaF.name(), viaF === f);
console.log(viaB instanceof Derived, viaB.name(), viaB === b);
console.log(viaR instanceof Rich, viaR === r);
