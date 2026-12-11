# pi-sandbox

[English](README.md) | [Castellano](README.es.md)

A Rust launcher that runs standalone [Pi](https://github.com/badlogic/pi-mono) inside a minimal Linux filesystem using Bubblewrap. Isolation applies to Pi and all its child processes, rather than relying on prompts or extensions.

The selected project is writable, the sandbox has its own persistent home directory, and networking is disabled by default. The launcher does not install dependencies, import host credentials, or change desktop configuration. If isolation fails, Pi is **not** run outside the sandbox.

## Installation

Install the latest **Linux x86_64** release:

```sh
curl -fsSL https://raw.githubusercontent.com/ewiggin/pi-sandbox/main/install.sh | sh
```

The installer downloads the binary, verifies its SHA-256 checksum, and installs it at `~/.local/bin/pi-sandbox`. It requires `curl`, `sha256sum`, and standard system utilities; no `sudo`, Rust, or Python is needed. It reports missing Pi or Bubblewrap dependencies without installing them.

If necessary, add the installation directory to your shell's `PATH`:

```sh
export PATH="$HOME/.local/bin:$PATH"
pi-sandbox --check
```

Run the installation command again to update. The executable is replaced atomically; credentials and sessions are preserved. To select a version or installation directory:

```sh
curl -fsSL https://raw.githubusercontent.com/ewiggin/pi-sandbox/main/install.sh |
  PI_SANDBOX_VERSION=v0.1.1 PI_SANDBOX_INSTALL_DIR="$HOME/.local/bin" sh
```

This executes code from the repository. [Review the installer](install.sh) before running it if needed. Checksums detect corruption but do not replace signatures or a trusted download source.

## Requirements

- Linux with user namespaces enabled.
- Bubblewrap with user namespace support and `--disable-userns`.
- The standalone ELF distribution of Pi, available in `PATH` or selected with `--pi-dir`. The npm wrapper is not supported.
- Project tools available under `/usr`. Private mise, pyenv, npm, or similar runtime installations are not mounted.

On Arch Linux, install Bubblewrap with `sudo pacman -S bubblewrap`.

Dependencies are checked before opening the project or creating state:

```sh
pi-sandbox --check
pi-sandbox --check --pi-dir /path/to/pi-distribution
```

The check prints executable paths and returns `0` when Bubblewrap is found and Pi is an ELF executable, or `1` for missing or invalid dependencies. It does not execute either program or verify versions, integrity, or namespace permissions. Namespace and Bubblewrap compatibility are checked when starting the sandbox. The launcher's `--help` and `--version` do not require these dependencies.

## Usage

```sh
# Offline smoke test, without credentials
pi-sandbox --project /path/to/project -- --version

# Interactive Pi with network access
pi-sandbox --project /path/to/project --network

# Authenticate without opening a browser from the sandbox
pi-sandbox --project /path/to/project --network -- auth login openai-codex --no-browser

# Pass Pi arguments after --
pi-sandbox --project /path/to/project --network -- --model openai-codex/gpt-5.4

# Inspect the environment without starting Pi
pi-sandbox --project /path/to/project --exec /bin/bash --noprofile --norc
```

The current directory is used when `--project` is omitted. The project is always mounted at `/workspace`. Choose a model available to your account, or use `/model` inside Pi. Authentication is also available through `/login`; paste OAuth codes or callback URLs manually when prompted.

Use `--pi-dir /path/to/directory-containing-pi` to select another standalone distribution. Update Pi from the host: its installation is read-only inside the sandbox.

### Shared authentication profiles

Use the same `--auth-profile NAME` across projects to reuse a login:

```sh
pi-sandbox --project ~/code/project-a --auth-profile personal --network
# Inside Pi: /login

pi-sandbox --project ~/code/project-b --auth-profile personal --network

# Separate profile for another account
pi-sandbox --project ~/code/work --auth-profile work --network
```

Authentication can also run without an interactive agent session:

```sh
pi-sandbox --auth-profile personal --network -- auth login openai-codex --no-browser
```

Only a dedicated credentials directory (`auth.json` and its locks) is shared. Agents can also create files there. Home directories, history, settings, extensions, and skills remain separate by project, exclusion rules, and profile. Changing exclusions keeps the profile's login but selects a separate home and history.

Profiles are stored at:

```text
~/.local/state/pi-sandbox/auth-profiles/<name>/auth.json
```

`--state-root` also changes this location. Names must contain 1–64 ASCII letters, digits, dots, hyphens, or underscores, starting with a letter or digit. New profiles start empty; existing host or project credentials are not imported.

**A shared profile is a trust boundary:** every agent using it can read, modify, or delete its credentials. Do not share profiles with untrusted repositories. Logging out or revoking credentials affects every project using that profile. Use dedicated accounts or keys with appropriate limits.

Without `--auth-profile`, credentials remain private to each project and exclusion-rule set. Shared profiles do not overwrite those private logins or histories.

### Excluding paths

The entire project directory is included by default. `--project` selects one base directory; it does not add multiple projects. Rules from `.pi-sandboxignore` and every `--ignore` argument are combined:

```sh
pi-sandbox --ignore .env --ignore secrets/ --network
pi-sandbox --project /path/to/project --ignore '*.pem' --network
```

Example `.pi-sandboxignore`:

```text
# Names matched at any depth
.env
secrets/
*.pem

# Paths relative to the project root
config/private.json
src/**/*.key
```

- Blank lines and lines starting with `#` are ignored; leading and trailing whitespace is trimmed. `.gitignore` is not read.
- Patterns without `/` match names at any depth. A trailing `/` matches directories only.
- Patterns containing `/` are relative to the project root. `*`, `?`, and `[abc]` match within a path component; `**` as a component matches zero or more levels.
- Quote command-line globs to prevent shell expansion.
- Negation (`!`), absolute paths, `..` components, and full gitignore syntax are not supported. Invalid rules prevent startup.

**Exclusions are enforced with protective mounts**, not instructions to Pi. Allowed paths remain directly writable on the host. Matching files are covered with inaccessible-content replacements, and matching directory trees with inaccessible, read-only replacements. Names may still appear in listings, but original contents cannot be read or written. Hardlink aliases inside the project are protected too, including aliases of files in excluded directories.

Important behavior:

- Matches are calculated **at startup**, not continuously. Unmatched patterns do not reserve future paths. Do not add or move secrets, or rearrange the host tree, while the sandbox is running; restart it to recalculate protection. Copies, backups, renamed copies, and Git history are not automatically protected.
- Symlinks are not followed during matching. A rule that excludes or may traverse a symlink prevents startup; exclude its real target or parent directory instead. Recursive patterns may reject symlinks conservatively.
- Protected paths are mount points and cannot be removed or replaced from the sandbox; their containing directories cannot be removed either. Allowed files retain normal save behavior.
- The tree, including excluded directories, is scanned for hardlink aliases. Unreadable trees fail closed, and large trees can take longer to start. With exclusions enabled, entry names must be UTF-8; the project root path itself may contain non-UTF-8 bytes.
- Changing rules selects separate state to avoid exposing history that may contain newly excluded data. Without a shared authentication profile, that rule set requires its own login. Restoring previous rules reuses the corresponding previous state. Exclusions do not erase host data or revoke credentials.

### State and credentials

Host `~/.pi`, sessions, extensions, skills, tokens, and keys are not copied into the sandbox. Without a shared profile, persistent state is isolated by **absolute project path and exclusion rules**:

```text
~/.local/state/pi-sandbox/<identity-sha256>/home/
```

This directory appears as `/home/sandbox`; Pi uses `~/.pi/agent`. Runs with the same identity share state; different projects do not. Moving a project changes its identity.

To reset state, remove its directory **from the host with all associated sessions stopped**. Use `--state-root` to change the storage location; it cannot be inside the project or contain it.

Pass an API key explicitly without putting it in command-line arguments (Bash):

```bash
read -rs -p 'API key: ' OPENAI_API_KEY; echo
export OPENAI_API_KEY
pi-sandbox --project /path/to/project --network --env OPENAI_API_KEY
unset OPENAI_API_KEY
```

**Passed variables and credentials stored inside the sandbox are accessible to agents.** The launcher protects the host; it does not hide Pi's own credentials from Pi. Use dedicated, limited credentials. Treat `--env NAME` as an explicit grant and avoid forwarding sensitive configuration indiscriminately.

## Isolation model

| Resource | Access |
| --- | --- |
| Selected project | Read/write, except excluded paths |
| Private home for the project and profile | Persistent read/write |
| Shared credentials | Only with explicit `--auth-profile NAME` |
| Private `/tmp` and `/run` | Ephemeral |
| `/usr`, compatibility `/bin`/`lib` paths, Pi installation | Read-only |
| System certificates and minimal configuration | Read-only |
| Real home, other projects, full `/etc`, `/sys` | Not mounted |
| Host SSH agent, D-Bus, Wayland/X11, Docker socket | Not mounted by the launcher |
| Host environment and extra file descriptors | Not inherited, except explicitly passed variables |
| Host processes | Hidden by a PID namespace and private `/proc` |
| Network | Disabled by default; `--network` shares the host network |

Capabilities are dropped, nested user namespaces are disabled, the terminal session is separated, and the sandbox terminates if its parent process disappears. There is no fallback to unsandboxed execution. `PI_OFFLINE` only reduces Pi's automatic activity; actual network isolation comes from the network namespace.

When both stdin and stdout are terminals, a dedicated pseudoterminal (PTY) relays input/output and window-size changes without sharing the host shell's controlling terminal. Terminal mode is restored on exit, and the process exit code is returned (`128 + signal` for signal termination). With pipes or redirection, execution is direct, without an added PTY or additional stdout/stderr merging.

### Security limitations

- **`--network` is not a provider allowlist.** It permits Internet, LAN, localhost, and abstract Unix sockets in the host network namespace. An agent can exfiltrate visible data or access unauthenticated local services. Setting `HTTP_PROXY` alone does not enforce proxy use.
- Remote providers require network access. Offline mode is suitable for local inspection and tests.
- Agents can modify or delete all non-excluded project paths, including `.git`. Use backups, commits, or disposable worktrees. Hidden files, `.env`, keys, and backups are visible unless excluded.
- Select a narrow project directory. Avoid host sockets, hardlinks to external files, and sensitive submounts: a bind mount does not sanitize its contents. Symlinks to unmounted external paths do not provide an escape, but hardlinks already refer to the same file.
- The host kernel and system binaries are shared. This is not a VM; there is no additional seccomp profile or CPU, memory, or disk quota. Hostile processes may exhaust resources or exploit kernel vulnerabilities.
- Terminal output is not filtered for escape sequences, OSC clipboard operations, or malicious content. In interactive mode, stdout and stderr share the PTY.
- Project configuration, extensions, and private state can execute code inside the sandbox and persist between sessions. Review generated scripts and state before running them outside it.

### Keep the launcher outside exposed projects

An agent working on this repository can modify its source, scripts, tests, and generated binaries. Building or executing a modified copy on the host can compromise the host. Install a reviewed binary outside projects exposed to agents, and do not reuse an agent-modifiable launcher without reviewing it:

```sh
install -Dm755 target/release/pi-sandbox "$HOME/.local/bin/pi-sandbox"
cd /path/to/project
pi-sandbox --network
```

## Building from source

Building requires Rust/Cargo 1.85+ and a C linker. Rust dependencies are pinned in `Cargo.lock` and compiled into the binary; they are not downloaded at runtime. Target machines do not need Rust or Python.

```sh
cargo build --release --locked
./target/release/pi-sandbox --help
install -Dm755 target/release/pi-sandbox "$HOME/.local/bin/pi-sandbox"
```

A normal build uses the build host's libc. To create a static musl package with a rustup-managed toolchain:

```sh
rustup target add x86_64-unknown-linux-musl
./scripts/build-release.sh
```

The script produces:

```text
dist/pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox
dist/pi-sandbox-x86_64-unknown-linux-musl.tar.gz
dist/pi-sandbox-x86_64-unknown-linux-musl.tar.gz.sha256
```

On ARM64 hosts, the default target is `aarch64-unknown-linux-musl`. Set `TARGET` to override it; cross-compilation also requires the appropriate linker and target. Binaries are specific to Linux and their architecture. **Bubblewrap, Pi, and system tools remain external dependencies**, even with a static launcher.

Verify and extract a package with:

```sh
sha256sum -c pi-sandbox-x86_64-unknown-linux-musl.tar.gz.sha256
tar -xzf pi-sandbox-x86_64-unknown-linux-musl.tar.gz
./pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox --help
```

Stop sessions before manually replacing binaries; do not extract a package over a running executable.

### GitHub releases

[The release workflow](.github/workflows/release.yml) runs on tag pushes and publishes a static Linux x86_64 executable, its SHA-256 checksum, and a tarball with its checksum. It checks formatting, Clippy, unit tests, offline installer tests, static linking, basic startup, missing-dependency diagnostics, and checksums. Full integration tests require a host with Pi and working user namespaces.

To use the standalone release executable:

```sh
sha256sum -c pi-sandbox-linux-x86_64.sha256
chmod +x pi-sandbox-linux-x86_64
./pi-sandbox-linux-x86_64 --check
```

## Tests

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked

# Run integration tests against the distributable static binary
PI_SANDBOX_TEST_BIN="$PWD/dist/pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox" \
  cargo test --locked --tests
```

Tests are written in Rust and use system shells for probes. They require no Python, credentials, or provider calls. Integration tests require Linux, working Bubblewrap, and standalone Pi; isolation failures are not silently skipped.

Coverage includes project writes, home persistence and separation, external links, environment and file-descriptor cleanup, process isolation, read-only mounts, network isolation and opt-in access, nested namespace restrictions, terminal behavior, exit codes, and real Pi startup. Tests also cover exclusion rules and aliases, state separation and compatibility, shared authentication profiles and credential locking, and refusal to fall back when Bubblewrap fails.
