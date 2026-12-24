function g(): void { const xs: { toString(): string }[] = []; class P { k = 1; m(): string { xs.push('a'); return 'p'; } } console.log(new P().m(), xs.length); } g();
