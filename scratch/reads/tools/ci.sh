#!/usr/bin/env bash
# ci.sh <run>: the results of a counting run
for j in $(gh run view $1 -R Bombatomica64/smelt --json jobs -q '.jobs[]|select(.status=="completed")|.databaseId'); do gh api --allow-escape-sequences repos/Bombatomica64/smelt/actions/jobs/$j/logs | sed 's/^[^ ]* //' | grep -aE "${2:-^(RUNS|RESULT|FAILED|OTHER|error|  *-->)}" | cut -c1-${3:-230}; done
