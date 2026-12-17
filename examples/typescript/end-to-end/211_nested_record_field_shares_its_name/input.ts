// A record whose field holds a record with a field of the same name
// (`content.video.content`). Each object view of `Post` keys its own entries by
// static names, while the nested `Video` builds owned keys: the two spellings
// of `content` must not be confused.
type Video = { type: "video"; id: number; content: { src: string } };
type Post = {
  type: "post";
  id: number;
  content: { body: string; video: Video };
};

const post: Post = {
  type: "post",
  id: 2,
  content: {
    body: "yo",
    video: { type: "video", id: 3, content: { src: "clip.mp4" } },
  },
};

console.log(Object.keys(post).join(","));
console.log(JSON.stringify(post));
