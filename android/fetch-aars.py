"""Fetch a set of Maven libraries and their runtime dependencies for the Gradle-free builds.

usage: python -I android/fetch-aars.py OUT_DIR group:artifact:version ...

Writes OUT_DIR/jars/*.jar (classes), OUT_DIR/res/<name>/ (an AAR's resources) and OUT_DIR/packages.txt
(the Java package of each AAR that has resources, for aapt2 --extra-packages). Downloads are checked
against the repository's .sha1 and cached in OUT_DIR/dl.
"""
import hashlib, io, os, re, shutil, sys, urllib.request, zipfile

REPOS = ["https://dl.google.com/android/maven2/", "https://repo1.maven.org/maven2/"]
# annotations nothing compiles against, and Kotlin 1.x jars whose classes kotlin-stdlib 2 already has
SKIP = {"org.jetbrains:annotations", "com.google.errorprone:error_prone_annotations",
        "com.google.code.findbugs:jsr305", "org.jetbrains.kotlin:kotlin-stdlib-jdk7", "org.jetbrains.kotlin:kotlin-stdlib-jdk8", "org.jetbrains.kotlin:kotlin-stdlib-common", "org.checkerframework:checker-qual", "com.google.j2objc:j2objc-annotations"}


def get(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read()


def fetch(path, cache):
    """`path` from the first repository that has it, verified by its .sha1."""
    dest = os.path.join(cache, path.replace("/", "_"))
    if os.path.exists(dest):
        return open(dest, "rb").read()
    for base in REPOS:
        try:
            data = get(base + path)
        except Exception:
            continue
        want = get(base + path + ".sha1").decode().split()[0].strip()
        if hashlib.sha1(data).hexdigest() != want:
            sys.exit(f"checksum mismatch: {base}{path}")
        open(dest, "wb").write(data)
        return data
    return None


def vkey(v):
    return [int(p) if p.isdigit() else -1 for p in re.split(r"[.\-]", v)]


def resolve(roots, cache):
    """Highest version of every runtime dependency reachable from the roots: {group:artifact: (version, pom)}."""
    best, todo = {}, list(roots)
    while todo:
        g, a, v = todo.pop()
        ga = f"{g}:{a}"
        if ga in SKIP or (ga in best and vkey(best[ga][0]) >= vkey(v)):
            continue
        pom = fetch(f"{g.replace('.', '/')}/{a}/{v}/{a}-{v}.pom", cache)
        if pom is None:
            sys.exit(f"not found: {ga}:{v}")
        pom = pom.decode("utf-8", "replace")
        best[ga] = (v, pom)
        body = re.sub(r"<dependencyManagement>.*?</dependencyManagement>", "", pom, flags=re.S)
        for d in re.findall(r"<dependency>(.*?)</dependency>", body, re.S):
            f = {k: (re.search(f"<{k}>(.*?)</{k}>", d) or [None, None])[1] for k in ("groupId", "artifactId", "version", "scope", "optional")}
            if f["scope"] in ("test", "provided") or f["optional"] == "true" or not f["version"]:
                continue
            todo.append((f["groupId"], f["artifactId"], f["version"].strip("[]()").split(",")[0]))
    return best


def main():
    out, roots = sys.argv[1], [r.split(":") for r in sys.argv[2:]]
    cache = os.path.join(out, "dl")
    os.makedirs(cache, exist_ok=True)
    for d in ("jars", "res"):  # rebuilt every run, so a dependency dropped from the tree doesn't linger
        shutil.rmtree(os.path.join(out, d), ignore_errors=True)
        os.makedirs(os.path.join(out, d))
    packages = []
    for ga, (v, pom) in sorted(resolve(roots, cache).items()):
        g, a = ga.split(":")
        kind = (re.search(r"<packaging>(.*?)</packaging>", pom) or [None, "jar"])[1]
        base = f"{g.replace('.', '/')}/{a}/{v}/{a}-{v}"
        if kind == "pom":
            continue
        data = fetch(base + ".aar", cache) if kind == "aar" else None
        if data is None:
            data = fetch(base + ".jar", cache)
            if data is None and kind != "aar":
                data = fetch(base + ".aar", cache)
                kind = "aar" if data else kind
            else:
                kind = "jar"
        if data is None:
            print(f"  (no artifact) {ga}:{v}")
            continue
        name = f"{g}.{a}"
        if kind == "jar":
            open(os.path.join(out, "jars", name + ".jar"), "wb").write(data)
        else:
            z = zipfile.ZipFile(io.BytesIO(data))
            names = z.namelist()
            if "classes.jar" in names:
                open(os.path.join(out, "jars", name + ".jar"), "wb").write(z.read("classes.jar"))
            res = [n for n in names if n.startswith("res/") and not n.endswith("/")]
            if res:
                for n in res:
                    p = os.path.join(out, "res", name, n[4:])
                    os.makedirs(os.path.dirname(p), exist_ok=True)
                    open(p, "wb").write(z.read(n))
                pkg = re.search(r'package="([^"]+)"', z.read("AndroidManifest.xml").decode("utf-8", "replace"))
                packages.append(pkg[1])
        print(f"  {ga}:{v} ({kind})")
    open(os.path.join(out, "packages.txt"), "w").write(":".join(packages))


if __name__ == "__main__":
    main()
