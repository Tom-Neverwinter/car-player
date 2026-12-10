"""Reads `llvm-readelf -lW` on stdin; exits 1 unless the library meets Play's 16 KB page-size rule."""
import sys

PAGE = 0x4000
bad = []
for line in sys.stdin:
    f = line.split()
    if not f or f[0] not in ("LOAD", "GNU_RELRO"):
        continue
    vaddr, memsz, align = int(f[2], 16), int(f[5], 16), int(f[-1], 16)
    if f[0] == "LOAD" and align < PAGE:
        bad.append(f"LOAD at {vaddr:#x} aligned to {align:#x}")
    if f[0] == "GNU_RELRO" and (vaddr + memsz) % PAGE:
        bad.append(f"GNU_RELRO ends at {vaddr + memsz:#x}, not on a 16 KB boundary")
print("\n".join(bad) or "16 KB page alignment: OK")
sys.exit(1 if bad else 0)
