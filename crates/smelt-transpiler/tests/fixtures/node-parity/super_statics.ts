class StaticsA { static get kind(): string { return "a"; } static make(): string { return "mA"; } }
class StaticsB extends StaticsA { static override get kind(): string { return "b" + super.kind; } static override make(): string { return "mB" + super.make(); } }
function staticsRows(): void {
console.log(StaticsB.kind, StaticsA.kind, StaticsB.make());
}
staticsRows();

class Statics2A { static count = 1; static raw = 0; static get twice(): number { return Statics2A.count * 2; } static set hidden(x: number) { Statics2A.raw = x; }
 static bump(): number { this.count++; return this.count; } }
class Statics2B extends Statics2A { static override bump(): number { const n = super.bump(); return n * 10; } static read(): number { return super.count + super.twice; }
 static put(): void { super.hidden = 9; super.count = 50; } }
function statics2Rows(): void {
console.log(Statics2B.bump(), Statics2A.count, Statics2B.count, Statics2B.read()); Statics2B.put(); console.log(Statics2A.raw, Statics2A.count, Statics2B.count);
}
statics2Rows();

class DeepstaticA { static tag = "A"; static who(): string { return this.tag; } }
class DeepstaticB extends DeepstaticA { static override tag = "B"; static override who(): string { return "b" + super.who(); } }
class DeepstaticC extends DeepstaticB { static override tag = "C"; }
function deepstaticRows(): void {
console.log(DeepstaticA.who(), DeepstaticB.who(), DeepstaticC.who());
}
deepstaticRows();
