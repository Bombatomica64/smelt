#!/bin/bash
cd ~/scratch/ownership-ceiling; C=~/scratch/data-layout/census/apps L=~/scratch/data-layout/lib; export TS="${TS:?the folder of the typescript package}"
run(){ find $2 \( -name '*.ts' -o -name '*.tsx' \) ! -name '*.d.ts' ! -path '*/node_modules/*' ! -path '*/dist/*' ! -path '*/migrations/*' -print0 | xargs -0 -n 100000 -s 2000000 timeout 300 node --stack-size=4000 --max-old-space-size=3000 tools/own.cjs $TS $1 > census/$1.json 2> census/$1.err; cut -c1-700 census/$1.json; head -c 300 census/$1.err; }
export -f run
xargs -P 3 -L 1 bash -c 'run $0 $1' <<X
changesets $C/changesets/packages
planck $C/planck/src
cannon $C/cannon/src
openfront $C/openfront/packages/engine
hono $L/hono/src
ghostfolio $C/ghostfolio/apps/api/src
actual $C/actual/packages/loot-core/src
excalidraw $C/excalidraw/packages
medusa $C/medusa/packages/modules
X
