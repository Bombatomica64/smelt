import { TrieRouter } from './router/trie-router/router'
const trie = new TrieRouter<string>()
trie.add('GET', '/user', 'a')
trie.add('GET', '/user/comments', 'b')
trie.add('GET', '/user/lookup/username/:username', 'c')
trie.add('GET', '/event/:id', 'd')
trie.add('POST', '/event/:id/comments', 'e')
trie.add('GET', '/static/*', 'f')
let hits = 0
for (let r = 0; r < 20000; r++) {
  hits += trie.match('GET', '/user/lookup/username/hey')[0].length
  hits += trie.match('POST', '/event/abcd1234/comments')[0].length
  hits += trie.match('GET', '/static/index.html')[0].length
}
console.log(hits)
