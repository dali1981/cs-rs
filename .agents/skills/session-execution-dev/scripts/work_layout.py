#!/usr/bin/env python3
"""Move work/ folders to the standard layout, repair links, and undo it all.

Run from anywhere inside the repository. Nothing is committed.

  work_layout.py start              record the starting point (index, files, broken links)
  work_layout.py move RENAMES.tsv   move, repoint broken links, rewrite old paths in text
  work_layout.py check              links broken since start, files git diff cannot show
  work_layout.py finish             check, record the end point, prove that undo works
  work_layout.py undo               put every file and the index back as they were at start
  work_layout.py links              list every broken link
  work_layout.py self-test

RENAMES.tsv has one `old<TAB>new` line per moved file or folder, relative to the root.
A file inside a moved folder that is renamed too gets its own line, with both full paths.
When reports move down into a folder inside their own folder (`review/<date>` to
`review/<date>/01-name`), list each report, and the folder itself: the folder's line only
rewrites text that names it. Each start has its own record, so an older one is never lost.
"""
import json, os, re, subprocess, sys, tempfile, time
from urllib.parse import unquote

MD = re.compile(r'\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)|^\s*\[[^\]^]+\]:\s*<?(\S+?)>?\s*$', re.M)
HTML = re.compile(r'(?:href|src)\s*=\s*"([^"]+)"')
CODE = re.compile(r'^(```|~~~).*?^\1\s*$|`[^`\n]*`', re.M | re.S)


def anchors(path):
    text = open(path, encoding="utf-8", errors="replace").read()
    found = set(re.findall(r'(?:id|name)="([^"]+)"', text))
    seen = {}
    for head in re.findall(r'^#{1,6}\s+(.*?)\s*#*$', re.sub(r'^(```|~~~).*?^\1\s*$', '', text, flags=re.M | re.S), re.M):
        head = re.sub(r'\[([^\]]*)\]\([^)]*\)', r'\1', head)
        slug = re.sub(r'[^\w\- ]', '', head.lower()).replace(' ', '-')
        found.add(slug if slug not in seen else f"{slug}-{seen[slug]}")
        seen[slug] = seen.get(slug, 0) + 1
    return found


def repo_files(root):
    out = subprocess.check_output(["git", "-C", root, "ls-files", "-z", "-co", "--exclude-standard"], text=True)
    return sorted(set(filter(None, out.split("\0"))))


def moved(path, renames):
    """Where `path` is after the renames (longest matching entry wins)."""
    for old in sorted(renames, key=len, reverse=True):
        if path == old or path.startswith(old + "/"):
            return renames[old] + path[len(old):]
    return path


def fix(root, renames):
    back = {new: old for old, new in renames.items()}
    # 1. repoint broken links: resolve from where the file used to be, then map the target
    edits = {}
    for rel, _, link in broken(root):
        target, sep, frag = link.partition("#")
        if not target or target.startswith("/"):
            continue
        was = os.path.normpath(os.path.join(os.path.dirname(moved(rel, back)), unquote(target)))
        now = moved(was, renames)
        if os.path.exists(os.path.join(root, now)):
            new = os.path.relpath(now, os.path.dirname(rel) or ".")
            edits.setdefault(rel, {})[link] = new + ("/" if target.endswith("/") else "") + sep + frag
    # 2. old paths written as text, with or without the leading "work/"
    words = {}
    for old, new in renames.items():
        words[old] = new
        if old.startswith("work/"):
            words[old[5:]] = new[5:]
    alts = []
    for old in sorted(words, key=len, reverse=True):
        # a folder moved inside itself (date -> date/01-name) must not be rewritten twice
        done = f"(?!{re.escape(words[old][len(old):])})" if words[old].startswith(old + "/") else ""
        inside = r"(?!/[\w.])" if done else ""  # its files have their own entries
        alts.append(re.escape(old) + done + inside + r"(?![\w-])")
    text_re = re.compile(r"(?<![\w-])(?:" + "|".join(alts) + ")")
    links_fixed = paths_fixed = 0
    for rel in repo_files(root):
        path = os.path.join(root, rel)
        if os.path.islink(path):  # its target may be outside the repository
            continue
        try:
            with open(path, encoding="utf-8", newline="") as f:
                before = text = f.read()
        except (UnicodeDecodeError, OSError):
            continue
        for old, new in edits.get(rel, {}).items():
            pat = r'(\]\(\s*<?|\]:\s*<?|(?:href|src)\s*=\s*")' + re.escape(old) + r'(?=[)\s>"]|$)'
            text, n = re.subn(pat, lambda m: m.group(1) + new, text, flags=re.M)
            links_fixed += n
        text, n = text_re.subn(lambda m: words[m.group()], text)
        paths_fixed += n
        if text != before:
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(text)
    print(f"{links_fixed} links repointed, {paths_fixed} old paths rewritten", file=sys.stderr)


def broken(root):
    out = []
    for rel in repo_files(root):
        path = os.path.join(root, rel)
        if not rel.endswith((".md", ".html")) or os.path.islink(path) or not os.path.isfile(path):
            continue
        text = open(path, encoding="utf-8", errors="replace").read()
        if rel.endswith(".md"):
            # blank out code but keep line numbers
            text = CODE.sub(lambda m: re.sub(r'[^\n]', ' ', m.group()), text)
        for m in (MD if rel.endswith(".md") else HTML).finditer(text):
            link = next(g for g in m.groups() if g)
            if re.match(r'[a-z][a-z0-9+.\-]*:', link, re.I):
                continue
            target, _, frag = link.partition("#")
            dest = os.path.normpath(os.path.join(os.path.dirname(path), unquote(target))) if target else path
            if target.startswith("/"):
                dest = os.path.join(root, target.lstrip("/"))
            line = text.count("\n", 0, m.start()) + 1
            if not os.path.exists(dest):
                out.append((rel, line, link))
            elif frag and dest.endswith(".md") and not re.fullmatch(r'L\d+.*', frag) and unquote(frag) not in anchors(dest):
                out.append((rel, line, link))
    return out


def git(root, *args, index=None, stdin=None):
    env = dict(os.environ, GIT_INDEX_FILE=index) if index else None
    return subprocess.run(["git", "-C", root, *args], check=True, env=env, input=stdin,
                          stdout=subprocess.PIPE).stdout


def records(root):
    base = os.path.join(git(root, "rev-parse", "--absolute-git-dir").decode().strip(), "work-layout")
    return base, sorted(os.listdir(base)) if os.path.isdir(base) else []


def load(root):
    base, names = records(root)
    if not names:
        sys.exit("no starting point: run `work_layout.py start` first")
    path = os.path.join(base, names[-1])
    with open(path, encoding="utf-8") as f:
        return path, json.load(f)


def save(path, record):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(record, f, indent=1)


def files_tree(root):
    """A git tree of every file as it is now, without touching the real index."""
    real = os.path.join(root, git(root, "rev-parse", "--git-path", "index").decode().strip())
    with tempfile.TemporaryDirectory() as d:
        index = os.path.join(d, "index")
        if os.path.exists(real):
            with open(real, "rb") as src, open(index, "wb") as dst:
                dst.write(src.read())
        git(root, "add", "-A", index=index)
        return git(root, "write-tree", index=index).decode().strip()


def ignored(root):
    out = git(root, "ls-files", "-z", "-o", "-i", "--exclude-standard", "--", "work").decode()
    return [p for p in out.split("\0") if p]


def start(root):
    record = {"index": git(root, "write-tree").decode().strip(), "before": files_tree(root),
              "broken": [[rel, link] for rel, _, link in broken(root)], "ignored": ignored(root), "renames": {}}
    base, _ = records(root)
    os.makedirs(base, exist_ok=True)
    path = os.path.join(base, f"{time.time_ns()}.json")
    save(path, record)
    print(f"starting point recorded in {path}")


def move_file(root, old, new):
    os.makedirs(os.path.dirname(os.path.join(root, new)), exist_ok=True)
    if git(root, "ls-files", "--", old):
        git(root, "mv", old, new)
    else:
        os.rename(os.path.join(root, old), os.path.join(root, new))


def move(root, renames):
    path, record = load(root)
    if record["renames"] or "after" in record:
        sys.exit("this starting point was already used: run `start` again before another move")
    # validate everything first, so that a bad list moves nothing
    errors = [f"missing: {old}" for old in renames if not os.path.lexists(os.path.join(root, old))]
    errors += [f"already exists: {new}" for new in renames.values() if os.path.lexists(os.path.join(root, new))]
    errors += [f"two sources for: {new}" for new in set(renames.values()) if list(renames.values()).count(new) > 1]
    errors += [f"outside the repository: {p}" for pair in renames.items() for p in pair
               if os.path.isabs(p) or os.path.normpath(p) != p or p.startswith("..")]
    if errors:
        sys.exit("\n".join(errors))
    save(path, dict(record, renames=renames))
    done = {}
    for old in sorted(renames, key=len):  # folders before the files inside them
        if renames[old].startswith(old + "/"):
            continue
        now = moved(old, done)
        if now != renames[old]:
            move_file(root, now, renames[old])
        done[old] = renames[old]
    fix(root, renames)


def check(root):
    _, record = load(root)
    known = {(moved(rel, record["renames"]), link) for rel, link in record["broken"]}
    # a link that was already broken may have had an old path in it rewritten
    left = {rel for rel, _ in known}
    new = [b for b in broken(root) if (b[0], b[2]) not in known]
    for rel, line, link in new:
        print(f"broken since start{' (this file had broken links before)' if rel in left else ''}: {rel}:{line}: {link}")
    before = {moved(p, record["renames"]) for p in record["ignored"]}
    hidden = [p for p in ignored(root) if p not in before]
    for p in hidden:
        print(f"ignored by git, so git diff and undo miss it; run `git add -N -f` on it: {p}")
    print(f"{len(new)} links broken since start, {len(hidden)} hidden files", file=sys.stderr)
    return not new and not hidden


def undo_patch(root, record):
    return git(root, "diff", "--binary", "--no-renames", record["after"], record["before"])


def finish(root):
    ok = check(root)
    path, record = load(root)
    record["after"] = files_tree(root)
    patch = undo_patch(root, record)
    if patch:
        git(root, "apply", "--check", "--whitespace=nowarn", stdin=patch)
        with tempfile.TemporaryDirectory() as d:
            index = os.path.join(d, "index")
            git(root, "read-tree", record["after"], index=index)
            git(root, "apply", "--cached", "--whitespace=nowarn", index=index, stdin=patch)
            assert git(root, "write-tree", index=index).decode().strip() == record["before"], "undo test failed"
    save(path, record)
    print("undo tested: `work_layout.py undo` puts everything back" if patch else "nothing changed since start")
    return ok


def undo(root):
    path, record = load(root)
    if "after" not in record:
        # an interrupted move: the end point is whatever is there now
        record["after"] = files_tree(root)
    back = {new: old for old, new in record["renames"].items()}
    patch = undo_patch(root, record)
    if patch:
        # fails without touching a file if a later edit is in the way
        git(root, "apply", "--check", "--whitespace=nowarn", stdin=patch)
        git(root, "apply", "--whitespace=nowarn", stdin=patch)
    before = set(record["ignored"])
    git(root, "read-tree", record["index"])
    for p in ignored(root):
        old = moved(p, back)
        if old != p and old in before:
            os.makedirs(os.path.dirname(os.path.join(root, old)), exist_ok=True)
            os.rename(os.path.join(root, p), os.path.join(root, old))
            try:
                os.removedirs(os.path.dirname(os.path.join(root, p)))
            except OSError:
                pass  # the folder still holds something
    for new in record["renames"].values():
        for folder, _, _ in os.walk(os.path.join(root, new), topdown=False):
            if not os.listdir(folder):
                os.rmdir(folder)
    os.rename(path, os.path.join(os.path.dirname(os.path.dirname(path)), "work-layout-undone.json"))
    print("undone")


def self_test():
    with tempfile.TemporaryDirectory() as d:
        d = os.path.realpath(d)

        def write(rel, text):
            os.makedirs(os.path.dirname(f"{d}/{rel}") or d, exist_ok=True)
            with open(f"{d}/{rel}", "w", encoding="utf-8") as f:
                f.write(text)

        def read(rel):
            with open(f"{d}/{rel}", encoding="utf-8") as f:
                return f.read()

        def state():
            found = {}
            for folder, dirs, names in os.walk(d):
                dirs[:] = [x for x in dirs if x != ".git"]
                for n in names:
                    p = os.path.join(folder, n)
                    found[os.path.relpath(p, d)] = os.readlink(p) if os.path.islink(p) else read(os.path.relpath(p, d))
            return found, git(d, "write-tree")

        with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False) as f:
            f.write("work/active/old\n")
            outside = f.name
        git(d, "init", "-q")
        write(".gitignore", "*.log\nREVIEW-POINTS.md\n")
        write("a.md", "# Hi there\n[ok](a.md#hi-there) [n](work/active/old/README.md#me) `work/active/old/`\n"
                      "work/review/day/ and review/day/r.md, not work/active/older\n")
        write("b.md", "[gone](nope.md) [bad](#nope) `[code](c.md)`\n")
        write("work/active/old/README.md", "# Me\n[s](sessions/S1-x.md)\n")
        write("work/active/old/sessions/S1-x.md", "[up](../README.md)\n")
        write("work/active/old/run.log", "ignored\n")
        write("work/review/day/r.md", "# R\n[code](../../../a.md)\n")
        write("work/review/day/note.md", "stays\n")
        os.symlink(outside, f"{d}/link.md")
        git(d, "add", "-A")
        write("b.md", read("b.md") + "unstaged edit\n")
        write("work/input/new.md", "untracked\n")
        first = state()

        start(d)
        renames = {"work/active/old": "work/active/2026-01-02-01-new",
                   "work/active/old/sessions/S1-x.md": "work/active/2026-01-02-01-new/sessions/S01-x.md",
                   "work/input/new.md": "work/review/day/new.md",
                   "work/review/day": "work/review/day/01-x", "work/review/day/r.md": "work/review/day/01-x/r.md"}
        try:
            move(d, {"work/active/old": "work/x", "work/none": "work/y"})
        except SystemExit:
            assert state() == first, "a bad list moved something"
        else:
            raise AssertionError("a bad list was accepted")
        move(d, renames)
        assert read("a.md") == (
            "# Hi there\n[ok](a.md#hi-there) [n](work/active/2026-01-02-01-new/README.md#me) `work/active/2026-01-02-01-new/`\n"
            "work/review/day/01-x/ and review/day/01-x/r.md, not work/active/older\n"), read("a.md")
        assert "(../../../../a.md)" in read("work/review/day/01-x/r.md")
        assert "(sessions/S01-x.md)" in read("work/active/2026-01-02-01-new/README.md")
        assert read("work/review/day/note.md") == "stays\n"
        with open(outside, encoding="utf-8") as f:
            assert f.read() == "work/active/old\n", "wrote through a symlink"
        os.unlink(outside)
        assert [link for _, _, link in broken(d)] == ["nope.md", "#nope"], broken(d)
        write("work/review/day/01-x/REVIEW-POINTS.md", "[lost](gone.md)\n")
        assert not check(d), "a hidden file was not reported"
        git(d, "add", "-N", "-f", "work/review/day/01-x/REVIEW-POINTS.md")
        assert not check(d), "a new broken link was not reported"
        write("work/review/day/01-x/REVIEW-POINTS.md", "points\n")
        assert finish(d)
        undo(d)
        assert state() == first, "undo did not restore everything"
    print("ok")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "self-test":
        self_test()
        sys.exit()
    if cmd not in ("start", "move", "check", "finish", "undo", "links") or (cmd == "move") != (len(sys.argv) == 3):
        sys.exit(__doc__)
    root = subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip()
    if cmd == "links":
        found = broken(root)
        for rel, line, link in found:
            print(f"{rel}:{line}: {link}")
        sys.exit(1 if found else 0)
    if cmd == "move":
        with open(sys.argv[2], encoding="utf-8") as f:
            move(root, dict(line.rstrip("\n").split("\t") for line in f if line.strip()))
        sys.exit()
    ok = {"start": start, "check": check, "finish": finish, "undo": undo}[cmd](root)
    sys.exit(1 if ok is False else 0)
