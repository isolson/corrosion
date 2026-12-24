# Measurements and cross-builds

## Real-library response times

The hero summarizes the author's side-by-side HTTP measurements on the same library of about 510 movies and 7,100 episodes. The browsing comparison covers the paged movie grid and episode list. Fetching all movies took longer. Results vary with library size, disk cache and hardware. The synthetic startup benchmark below measures a different workload.

| Typical time | Corrosion | Jellyfin | Corrosion advantage |
|---|---:|---:|---:|
| Item details | 0.4 ms | 43 ms | 110× |
| Search | 0.9 ms | 34 ms | 40× |
| Movie grid (50), 8 clients | 4.4 ms | 141 ms | 32× |
| Movie grid (50), 1 client | 3.5 ms | 56 ms | 16× |
| All movies | 34 ms | 245 ms | 7× |
| Episode list | 2.9 ms | 16 ms | 5× |

## Local binary, startup and idle memory

The Linux sizes are for static binaries. Startup and memory figures are medians from native builds on an Apple M4 Pro running macOS 26.4 with an empty library. A real library adds scan time and catalog memory.

| Measurement | Default build | VOD-only Core |
|---|---:|---:|
| Static Linux x86-64 musl release | 17,464,408 bytes | 9,111,280 bytes |
| Cold start to HTTP 200 on `GET /health` | 6.971 ms | 6.796 ms |
| Idle resident memory | 9,904 KiB | 8,816 KiB |

## Static Linux musl cross-build

Use Rust 1.100.1, the checked-in lockfile and the standard release profile. Keep the binaries unstripped.
On x86-64 Linux, install a C compiler and `musl-tools`. The reported build used the Rust linker and Zig 0.15.2 as the cross C toolchain on macOS.

```sh
rustup target add x86_64-unknown-linux-musl
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
target=x86_64-unknown-linux-musl
bin="target/$target/release/corrosion"
cargo build --locked --release --target "$target"
file "$bin" && wc -c < "$bin"
cargo build --locked --release --target "$target" --no-default-features
file "$bin" && wc -c < "$bin"
```

For the macOS cross-build, run this setup before the commands above, with Zig 0.15.2 on PATH.

```sh
tools=$(mktemp -d)
cat > "$tools/cc" <<'SH'
#!/bin/bash
exec zig cc -target x86_64-linux-musl "${@/--target=x86_64-unknown-linux-musl/--target=x86_64-linux-musl}"
SH
printf '%s\n' '#!/bin/sh' 'exec zig ar "$@"' > "$tools/ar"
chmod +x "$tools/cc" "$tools/ar"
export CC_x86_64_unknown_linux_musl="$tools/cc"
export AR_x86_64_unknown_linux_musl="$tools/ar"
```

## Runtime startup and RSS

Build native executables and run [scripts/measure.py](../scripts/measure.py):

```sh
cargo build --release --locked && cp target/release/corrosion target/full
cargo build --release --locked --no-default-features && cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

The script starts 11 fresh processes per build with empty state, no media, no tuner sources and no OIDC, timing each launch through the first `GET /health` 200 and reading RSS with `ps` one second later.

## Server codebase ratio

For server codebase size, [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) is roughly **20× larger** in server source volume than Corrosion's Rust server by the filter below (excluding web clients; scope and language both differ):

```sh
rev=877251bcaec3780d44b7657c54684dc28646b1c3
archive=$(mktemp)
curl -fsSL "https://codeload.github.com/jellyfin/jellyfin/tar.gz/$rev" -o "$archive"
python3 scripts/measure.py --jellyfin "$archive"
```
