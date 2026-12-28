#!/usr/bin/env bash
# push.sh <message>: put the variants of hand.py on the measurement branch and wait for the counts
cd ~/scratch/container-reads/wt
for l in app es-toolkit hono remeda; do git rm -rqf --sparse --ignore-unmatch scratch/reads/$l-shared scratch/reads/$l-free scratch/reads/$l-both scratch/reads/$l-dbl scratch/reads/$l-runs; for v in ${V:-shared free both}; do [ -d ../n/$l-$v ] || continue; mkdir -p scratch/reads/$l-$v; cp -r ../n/$l-$v/. scratch/reads/$l-$v/; done; done
git add -A --sparse scratch .github/workflows/scratch-reads.yml; git commit -qm "$1"; git push -q origin scratch/container-reads
sleep 15; R=$(gh run list -R Bombatomica64/smelt -b scratch/container-reads -L 1 --json databaseId -q '.[0].databaseId'); echo run $R
until gh run view $R -R Bombatomica64/smelt --json status -q .status | grep -q completed; do sleep 10; done
../ci.sh $R '^(RUNS|RESULT|FAILED|OTHER|error|  *(-->|\||[0-9]+ \|))|: (cannot|expected)' 260
