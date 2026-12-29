"""What sessions have run, against the lists the linker lays out by
(docs/performance/text-layout.md). For scripts/text_layout.sh:

    lists.py LIST SECTION write RUN...           write the list for the names
                                                 the binaries have
    lists.py LIST SECTION check WINDOWS RUN...   name what each run executed
                                                 that its list lacks, and fail
                                                 when that is in more than
                                                 WINDOWS places

A RUN is SCENARIO:NAMES:BINARY, NAMES a file of the symbols a session of
BINARY executed, one a line. LIST is the list of v0 names; the one of legacy
names is beside it.
"""
import re
import shutil
import subprocess
import sys

LIST, SECTION, MODE, *ARGS = sys.argv[1:]

HEADER = """\
# The functions an idle session runs (docs/performance/text-layout.md): build.rs has
# the linker put them side by side, so the code a session keeps in memory is
# what it runs and not whatever the default order left beside it.
#
# A [group] is one run of code. What each scenario adds to those before it is
# two: first what a later one runs as well (shared), then the rest (alone).
# One symbol pattern a line, sorted within its group. A v0 name keeps its
# type arguments; a legacy name keeps its path. `*` covers build details.
#
# Written by scripts/text_layout.sh profile from idle sessions of the
# release and the dist build — take it again there, never edit it by hand.
"""

# The scenarios, in the order the linker lays out what each adds.
SCENARIOS = [
    ("configured", "a configured session"),
    ("first-run", "a first run"),
    ("plugins", "with plugins"),
    ("daily", "the first launch of a day"),
    ("mcp", "with mcp servers"),
    ("turns", "after two turns"),
    ("anthropic", "after two turns in the anthropic format"),
    ("responses", "after two turns in the responses format"),
]

# The kernel maps the 64 kB around a page that is touched.
WINDOW = 1 << 16

# A legacy-mangled Rust symbol: `_ZN{path}17h{16 hex}E`, and after it
# whatever a local symbol gained on the way (`.llvm.123`, `.6455`).
LEGACY = re.compile(r"^(_ZN.*17h)[0-9a-f]{16}E(?:\.[A-Za-z0-9_.]+)?$")
# What moves in a v0 name between builds, and what is left of it. The type
# arguments stay.
MOVES = [
    # A crate's hash.
    (re.compile(r"Cs[0-9A-Za-z]+_"), "Cs*_"),
    # Where in the name an earlier part of it was: a hash can change length.
    (re.compile(r"B[0-9A-Za-z]{1,2}_"), "B*_"),
    # An impl block by its place in the module, the first without a number
    # (`MNt…`, `Ms_Nt…`, `Ms0_Nt…`): one more above it renames all it has.
    (re.compile(r"([MX])(?:s[0-9A-Za-z]{0,2}_)?(?=[NCB])"), r"\1*"),
    # A closure by its place in the function (`s_0`, `s0_0`).
    (re.compile(r"s[0-9A-Za-z]{0,2}_(?=0)"), "s*_"),
]
# What build.rs takes a pattern to be made of.
PATTERN = re.compile(r"^[A-Za-z0-9_$.*]+$")


def pattern(name):
    """The name with what moves between builds left to a `*`."""
    legacy = LEGACY.match(name)
    if legacy:
        return legacy.group(1) + "*"
    if not name.startswith("_R"):
        return name
    # A local LLVM suffix (.llvm.123, .6455) can change or disappear.
    stem = name.split(".", 1)[0]
    for moved, left in MOVES:
        stem = moved.sub(left, stem)
    return stem + "*"


BODIES = {}


def functions(binary):
    """The binary's own names by (address, size, section): shared code counts once."""
    if binary not in BODIES:
        out = subprocess.run(
            ["nm", "--defined-only", "--format=sysv", binary], capture_output=True, text=True, check=True
        ).stdout
        bodies = {}
        for row in ([cell.strip() for cell in line.split("|")] for line in out.splitlines()):
            if len(row) == 7 and row[2] in {"t", "T", "w", "W"} and row[4]:
                bodies.setdefault((int(row[1], 16), int(row[4], 16), row[6]), set()).add(row[0])
        BODIES[binary] = bodies
    return BODIES[binary]


def executed(run):
    """Its scenario, its binary, and which of the binary's bodies it ran."""
    scenario, names, binary = run.split(":", 2)
    ran = {line.strip() for line in open(names) if line.strip()}
    # LLVM can fold identical functions together. Callgrind sees one name,
    # but the input section may be named after any alias of the same body.
    own = [body for body, aliases in functions(binary).items() if not aliases.isdisjoint(ran)]
    if not own:
        sys.exit(f"{binary}, {scenario}: ran nothing of its own: the profile did not work")
    return scenario, binary, len(ran), own


def list_for(binaries):
    """The list of the names the binaries were built with."""
    # Inspect the actual binaries, not this shell's flags (--no-build). Even
    # legacy builds have v0 allocator shims; look at this crate's own names.
    formats = {any(n.startswith("_R") and "10alter_zero" in n
                   for aliases in functions(binary).values() for n in aliases)
               for binary in binaries}
    if len(formats) != 1:
        sys.exit("release and dist use different mangling; rebuild both before profiling")
    return LIST if formats.pop() else LIST.removesuffix(".txt") + "-legacy.txt"


def groups(ran_by):
    """The list's groups, each a title and its patterns, from what ran in each
    scenario. A session keeps in memory whole what it runs a part of here and
    there, so what a scenario shares with a later one is not spread over what
    it alone runs."""
    listed = set()
    for at, (key, title) in enumerate(SCENARIOS):
        fresh = ran_by[key] - listed
        listed |= fresh
        later = set().union(*(ran_by[after] for after, _ in SCENARIOS[at + 1 :]))
        yield f"{title} - shared", sorted(fresh & later)
        yield f"{title} - alone", sorted(fresh - later)


def write(runs):
    ran_by = {key: set() for key, _ in SCENARIOS}
    for scenario, binary, ran, own in runs:
        defined = functions(binary)
        usable = {pattern(name) for body in own for name in defined[body]}
        usable = {p for p in usable if PATTERN.fullmatch(p)}
        # Estimate from normalized names: legacy patterns include a generic
        # function's whole family, v0 normally only copies of the same instance.
        taken = sum(size for (_, size, _), aliases in defined.items()
                    if any(pattern(name) in usable for name in aliases))
        print(
            f"{binary}, {scenario}: ran {ran} functions, {len(own)} its own"
            f" ({sum(size for _, size, _ in own) // 1024} kB);"
            f" {len(usable)} patterns, which take {taken // 1024} kB of it",
            file=sys.stderr,
        )
        ran_by[scenario] |= usable

    found = len(ran_by[SCENARIOS[0][0]])
    if found < 500:
        sys.exit(f"only {found} functions found: the profile did not work")
    listed = [(title, patterns) for title, patterns in groups(ran_by) if patterns]
    path = list_for({binary for _, binary, _, _ in runs})
    print(f"writing {path}", file=sys.stderr)
    with open(path, "w") as out:
        out.write(HEADER)
        for title, patterns in listed:
            out.write(f"[{title}]\n" + "".join(f"{p}\n" for p in patterns))
    for title, patterns in listed:
        print(f"[{title}]: {len(patterns)} functions", file=sys.stderr)


def readable(names):
    """The names as their source has them, where a demangler is at hand."""
    if not shutil.which("c++filt"):
        return names
    out = subprocess.run(["c++filt"], input="\n".join(names), capture_output=True, text=True)
    return out.stdout.splitlines() if out.returncode == 0 else names


def check(runs, limit):
    stale = False
    for scenario, binary, _, own in runs:
        defined = functions(binary)
        if not any(section == SECTION for _, _, section in defined):
            sys.exit(f"{binary} has no {SECTION} section: it was not laid out")
        path = list_for({binary})
        listed = {line.strip() for line in open(path)}
        # A listed one that is outside all the same can't be moved: it has no
        # section of its own, like the TLS library's hand-written assembly.
        missing = sorted(body for body in own if body[2] != SECTION
                         and not any(pattern(name) in listed for name in defined[body]))
        windows = {at for start, size, _ in missing
                   for at in range(start // WINDOW, (start + size - 1) // WINDOW + 1)}
        print(
            f"{binary}, {scenario}: ran {len(own)} functions of its own, {len(missing)} of them"
            f" not in {path} ({sum(size for _, size, _ in missing)} bytes, in {len(windows)}"
            f" windows of {WINDOW // 1024} kB)"
        )
        for (_, size, _), name in zip(missing, readable([min(defined[body]) for body in missing])):
            print(f"  {size:>6}  {name}")
        stale |= len(windows) > limit
    if stale:
        sys.exit(f"over {limit} windows: take the profile again"
                 " (scripts/text_layout.sh profile) and build with it")


if MODE == "write":
    write([executed(run) for run in ARGS])
else:
    check([executed(run) for run in ARGS[1:]], int(ARGS[0]))
