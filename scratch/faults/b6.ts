function g(): void { const xs: { a: number }[] = []; class P { k = 1; m(): string { xs.push({ a: 1 }); return 'p'; } } console.log(new P().m(), xs.length); } g();
