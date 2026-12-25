# Load for the real daemon to find: CPU and memory, and from the first one disk writes. Ends by
# itself, should the test not.
import os, sys, threading, time

kind, burn_dir = sys.argv[1], sys.argv[2]
END = time.monotonic() + 180
memory = bytearray(os.urandom(1 << 20) * (300 if kind == 'a' else 150))


def disk():
    path = os.path.join(burn_dir, 'burn.bin')
    block = os.urandom(1 << 20)
    while time.monotonic() < END:
        with open(path, 'wb') as f:
            f.write(block)
            f.flush()
            os.fsync(f.fileno())
        time.sleep(0.5)


if kind == 'a':
    threading.Thread(target=disk, daemon=True).start()
busy = 0.06 if kind == 'a' else 0.02
while time.monotonic() < END:
    start = time.monotonic()
    while time.monotonic() - start < busy:
        pass
    time.sleep(0.1 - busy)
