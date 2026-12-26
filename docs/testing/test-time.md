# Test time

What a change waits for before its tests answer, and what keeps that short.
Measured on four cores and 15 GB with the pinned toolchain unless it says
otherwise.

## The tests wait more than they compute

The library's 9,674 unit tests need 68 s of processor time and took 128 s at
libtest's default of a thread a core. 129 of them run for a second or more, in
the real time of a terminal, a shell or a scripted turn, and those held all
four threads while thousands of quick ones queued. `RUST_TEST_THREADS` in
`.cargo/config.toml` is 16:

| threads | unit tests |
| --- | --- |
| 4, a thread a core | 128 s |
| **16** | **41 s** |
| 32 | 30 s |

Sixteen rather than thirty-two leaves room on CI's three-core Macs for the
tests that hold a frame budget. A variable set in the shell wins, and so does
`-- --test-threads=N`.
