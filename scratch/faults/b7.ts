function g(): void { const xs: any = []; const f = (): number => 3; class P { k = 1; m(): number { return f() + xs.length; } } console.log(new P().m(), xs.length); } g();
