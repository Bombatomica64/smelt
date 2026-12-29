#!/usr/bin/env bash
T=/mnt/shared-data/lorenzo/scratch/dead-emit/clean/target/compat-repos/remeda/packages/remeda/node_modules/typescript
cd ~/scratch/data-layout/census && mkdir -p apps
get(){ [ -d apps/$1/.git ] || { git init -q apps/$1; git -C apps/$1 fetch -q --depth 1 https://github.com/$2 $3 && git -C apps/$1 checkout -q FETCH_HEAD; }; }
get labeler actions/labeler 720a775701cf71475f3dc6170f56983c53e560da
get changesets changesets/changesets 808bb6e477f7c5f0da7022d42d6b1a404d6f998a
get rsshub DIYgod/RSSHub 03b9a23821851f7f128c4cada55fb8e42b295af1
du -sh apps
run(){ find $PWD/apps/$1/$2 \( -name '*.ts' -o -name '*.tsx' \) ! -name '*.d.ts' ! -path '*/node_modules/*' | LIST=1 xargs -n 100000 -s 2000000 node --max-old-space-size=5000 census.cjs $T $1 > $1.txt 2> $1.err; head -1 $1.txt; head -3 $1.err; }
run labeler src; run changesets packages; run rsshub lib
grep -h ' narrowed' changesets.txt rsshub.txt labeler.txt | cut -c1-170 | head -30
