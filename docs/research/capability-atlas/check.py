"""Validate research links and source line bounds. Requires the audited Git objects.
python3 docs/research/capability-atlas/check.py
Optional --external issues HEAD only, once per distinct URL without fragment.
"""
import collections
import concurrent.futures
import functools
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

here = pathlib.Path(__file__).resolve().parent
root = here.parents[2]
source = re.compile(r"https://github.com/ShamanicArts/manifold/blob/([0-9a-f]{7,40})/(.+?)(?:#L(\d+)(?:-L(\d+))?)?$")
references = collections.defaultdict(set)
errors, local, pins = [], 0, 0

@functools.lru_cache(None)
def lines(revision, filename):
    proc = subprocess.run(["git","show",revision+":"+filename],cwd=root,capture_output=True)
    return len(proc.stdout.splitlines()) if proc.returncode == 0 else None

def slug(s):
    return re.sub(r"[^\w -]", "", s.strip().lower()).replace(" ", "-")

for p in sorted(here.glob("*.md")):
    for number, line in enumerate(p.read_text().splitlines(),1):
        loc = f"{p.name}:{number}"
        for link in re.findall(r"\]\(((?:[^()\s]|\([^()\s]*\))+)\)", line):
            pin = source.fullmatch(link)
            if pin:
                pins += 1
                sha, path, a, b = pin.groups()
                n = lines(sha,urllib.parse.unquote(path))
                if n is None or (a and not 1 <= int(a) <= int(b or a) <= n):
                    errors.append((loc,link,n))
            elif link.startswith(("https://","http://")):
                references[link.split("#",1)[0]].add(loc)
            elif not link.startswith("mailto:"):
                local += 1
                path, _, anchor = link.partition("#")
                dest = (p.parent / urllib.parse.unquote(path)) if path else p
                if not dest.exists():
                    errors.append((loc,link,"missing"))
                elif anchor and dest.suffix == ".md" and not any(slug(h.lstrip("#")) == anchor for h in dest.read_text().splitlines() if h.startswith("#")):
                    errors.append((loc,link,"anchor"))
print(f"{local} local links, {pins} pinned links, {lines.cache_info().currsize} distinct revision/file pairs, {len(references)} external URLs (no fragments), {len(errors)} errors")
for e in errors:
    print(*e)

# A redirected or blocked HEAD can be inconclusive. This does not test page content.
class KeepHead(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,req,fp,code,msg,headers,newurl):
        if not newurl.startswith(("https://","http://")):
            return None
        return urllib.request.Request(newurl,method="HEAD")

def check_group(urls):
    client = urllib.request.build_opener(KeepHead)
    for url in sorted(urls):
        try:
            req = urllib.request.Request(url,method="HEAD",headers={"User-Agent":"DocumentationLinkCheck/1.0"})
            with client.open(req,timeout=7) as r:
                result = r.status
        except Exception as e:
            result = getattr(e,"code",type(e).__name__)
        print(result,url,",".join(sorted(references[url])),flush=True)
        if result == 429:
            break
        time.sleep(0.35)

if "--external" in sys.argv:
    groups = collections.defaultdict(list)
    for url in references:
        groups[urllib.parse.urlsplit(url).netloc].append(url)
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as executor:
        list(executor.map(check_group,groups.values()))
sys.exit(bool(errors))
