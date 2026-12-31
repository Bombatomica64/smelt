import urllib.parse as forms
from urllib.parse import parse_qs, urlparse


def inspect_target(target: str) -> None:
    parsed = urlparse(target)
    print(parsed)
    print(parsed.path, parsed.params, parsed.query, parsed.fragment)
    print(parsed.scheme, parsed.netloc, parsed.hostname)
    print(parsed.geturl())
    print(parse_qs(parsed.query))
    print(forms.parse_qsl(parsed.query, keep_blank_values=True))


inspect_target("/a/../b;p?item=a+b&item=%C3%A9&blank=&flag#top")
inspect_target("HTTP://me:pw@[FE80::1%25Eth0]:8000/a;b/c?x=%26%3D%2B#end")
print(urlparse("//EXAMPLE.org/p#f", scheme="https", allow_fragments=False).geturl())
print(parse_qs("k=one&k=two")["k"][1])
print(forms.parse_qs("v=1;v=2;k", True, separator=";"))
print(forms.unquote("a+b%20c&x=%zz"), forms.unquote_plus("a+b%2Bc&x=%FF"))
try:
    print(forms.parse_qsl("missing", strict_parsing=True))
except ValueError:
    print("bad field")
try:
    print(urlparse("https://[bad]/").path)
except ValueError:
    print("bad address")

print(forms.quote("/a b+c*~%&é"))
print(forms.quote_plus("/a b+c*~%&é", safe="/"))
print(forms.urlencode(forms.parse_qsl("x=first&blank=&x=a%2Bb", keep_blank_values=True)))
print(forms.urlencode({"clé": "value /", "blank": "", "a b": "*~+"}, safe="/"))
pairs = [("a", "1"), ("a", "2")]
fields = {"a": "x y", "b": "z"}
print(forms.urlencode(pairs, doseq=True))
print(forms.urlencode(fields))
print(forms.urlencode([]) == forms.urlencode({}) == "")
