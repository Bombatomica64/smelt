cd ~/scratch/container-reads/wt
for l in orders orderslit depot depotlit; do for v in b0 read all; do mkdir -p scratch/reads/$l-$v; cp -r ../n/$l-$v/. scratch/reads/$l-$v/; done; done
sed -i 's/lib: \[.*\]/lib: [ orders, orderslit ]/' .github/workflows/scratch-reads.yml
git add -A --sparse scratch .github/workflows/scratch-reads.yml; git commit -qm "$1"; git push -q origin scratch/container-reads
sleep 15; R=$(gh run list -R Bombatomica64/smelt -b scratch/container-reads -L 1 --json databaseId -q '.[0].databaseId'); echo run $R
until gh run view $R -R Bombatomica64/smelt --json status -q .status | grep -q completed; do sleep 10; done
../ci.sh $R '^(RUNS|RESULT|FAILED|OTHER|error|  *(-->|\||[0-9]+ \|))' 220
