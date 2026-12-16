import json
import subprocess
import sys
from pathlib import Path


def main():
    root = Path(__file__).resolve().parents[1]
    build = subprocess.Popen(
        ["cargo", "test", "--workspace", "--all-targets", "--no-run", "--locked", "--message-format=json-render-diagnostics"],
        cwd=root, stdout=subprocess.PIPE, text=True, encoding="utf-8",
    )
    executables = set()
    for line in build.stdout:
        message = json.loads(line)
        if message.get("reason") == "compiler-artifact" and message["profile"]["test"] and message.get("executable"):
            executables.add(message["executable"])
    if build.wait():
        return 1
    count = 0
    for executable in sorted(executables):
        listed = subprocess.run([executable, "--list", "--format=terse"], cwd=root, capture_output=True, text=True, encoding="utf-8", timeout=5, check=True)
        for line in listed.stdout.splitlines():
            if not line.endswith(": test"):
                continue
            name = line.removesuffix(": test")
            try:
                result = subprocess.run([executable, name, "--exact", "--test-threads=1", "--nocapture"], cwd=root, capture_output=True, text=True, encoding="utf-8", timeout=12)
            except subprocess.TimeoutExpired:
                print(f"FAIL {name}: exceeded twelve seconds", flush=True)
                return 1
            if result.returncode:
                print(result.stdout + result.stderr, flush=True)
                return 1
            count += 1
            print(f"PASS {Path(executable).stem}: {name}" if "1 passed" in result.stdout else f"SKIP {name}", flush=True)
    if not count:
        raise RuntimeError("No behavior tests discovered")
    print(f"Checked {count} tests, one process and one thread at a time; twelve-second limit per test.", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
