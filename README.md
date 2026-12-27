# PETS Configurator

[![Crates.io](https://img.shields.io/crates/v/pets-configurator)](https://crates.io/crates/pets-configurator)
[![CI](https://github.com/butlerx/pets-configurator/actions/workflows/ci.yml/badge.svg)](https://github.com/butlerx/pets-configurator/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/crates/l/pets-configurator)](LICENSE)

A configuration management system for computers that are Pets, not Cattle.

For people who administer a handful of machines — a laptop, a workstation, that
personal server in Sweden — all fairly different and all Very Important. These
systems are not Cattle. They're Pets. Almost Family.

This is a Rust rewrite of the original [Pets](https://github.com/ema/pets)
project. See the original for
[design decisions](https://github.com/ema/pets/tree/master?tab=readme-ov-file#design-overview).

## How it works

Pets is driven primarily by comments embedded in config files, not a DSL. Drop
config files into a directory (`~/pets` by default), annotate them with
`# pets:` directives, and run `pets`. Named `*.petsfile` sidecars cover formats
that cannot contain comments, while an optional `.pets.toml` handles
repository-level resources. Pets will:

1. **Install packages** listed in `package` directives
2. **Validate** changes with the `pre` command (if specified)
3. **Copy or symlink** files to their destination
4. **Set ownership and permissions** (`owner`, `group`, `mode`)
5. **Run post-update commands** like service reloads (`post`)

Files without inline directives or a matching `*.petsfile` sidecar are ignored.
Directory structure is arbitrary.

## Quick start

```bash
cargo install pets-configurator
```

Create `~/pets/gitconfig` with:

```gitconfig
# pets: package=git
# pets: symlink=~/.gitconfig

[user]
    name = Your Name
    email = you@example.com
[push]
    default = simple
```

Preview what would happen:

```bash
pets --dry-run
```

Apply:

```bash
pets
```

## Prebuilt binaries

New [GitHub releases](https://github.com/butlerx/pets-configurator/releases) attach
`pets-<target>.tar.gz` archives containing the `pets` executable, with matching
`.tar.gz.sha256` checksums:

| Target                         | Platform                                      |
| ------------------------------ | --------------------------------------------- |
| `x86_64-unknown-linux-gnu`      | Intel/AMD Linux, glibc 2.17+                   |
| `aarch64-unknown-linux-gnu`     | ARM64 Linux, glibc 2.17+                       |
| `x86_64-unknown-linux-musl`     | Static Intel/AMD Linux; Alpine and DSM         |
| `aarch64-unknown-linux-musl`    | Static ARM64 Linux; Alpine                    |
| `x86_64-apple-darwin`           | Intel macOS 11+                               |
| `aarch64-apple-darwin`          | Apple Silicon macOS 11+                       |

Download the archive and checksum for your machine, verify the checksum with
`sha256sum -c <archive>.sha256` (or `shasum -a 256 -c <archive>.sha256` on macOS),
then extract it with `tar -xzf <archive>`. Older releases may not have binaries.

### Building release assets locally

From a checkout of this repository, with [mise](https://mise.jdx.dev/) installed:

```sh
mise install rust zig cargo:cargo-zigbuild
mise run --skip-tools release:build x86_64-unknown-linux-musl
mise run --skip-tools release:package x86_64-unknown-linux-musl
```

These executable task files live in `.mise/tasks/release/` and are the same
commands used by the GitHub release workflow. The build task uses `cargo zigbuild`
with pinned Zig and cargo-zigbuild versions. GNU targets explicitly select glibc
2.17; macOS targets use the Apple SDK and default to macOS 11. Build macOS targets
on macOS, or supply `SDKROOT` pointing to an existing macOS SDK when cross-building.
Cross-compiled binaries are not executed on an incompatible build host.

To upload the generated archive and checksum to an **existing** release, after
authenticating GitHub CLI:

```sh
GH_REPO=butlerx/pets-configurator mise run --skip-tools release:upload vX.Y.Z x86_64-unknown-linux-musl
```

Uploads replace assets of the same name, making a failed release job rerunnable.

## Usage

```
pets [OPTIONS] [COMMAND]

Options:
    --conf-dir <DIR>  Configuration directory [default: ~/pets, env: PETS_DIR]
    --check           Check for drift without applying changes (exit 1 if drift)
    --debug           Show debugging output
    --dry-run         Show changes with diffs without applying them
    --no-backup       Disable backup creation before overwriting files
-h, --help            Print help
-V, --version         Print version

Commands:
    clean-backups     Remove all .pets-backup files from destination directories
    completions       Generate shell completions (bash, zsh, fish, etc.)
    sync              Synchronize the discovered or configured Pets repository
```

When the current directory or one of its parents contains `.pets.toml`, `pets`
automatically uses that directory. Run `pets sync` to make this repository-aware
workflow explicit.

To use a different configuration directory:

```bash
pets --conf-dir /etc/pets
# or
export PETS_DIR=/etc/pets
pets
```

Preview changes with diffs:

```bash
sudo pets --dry-run
```

Check for drift in CI or cron (exits non-zero if anything is out of sync):

```bash
sudo pets --check
```

Clean up backup files:

```bash
sudo pets clean-backups
```

Generate shell completions:

```bash
pets completions bash > /etc/bash_completion.d/pets
pets completions zsh > ~/.zfunc/_pets
pets completions fish > ~/.config/fish/completions/pets.fish
```

See [sample_pet](./sample_pet) for example configurations.

## Supported platforms

| Platform        | Package managers        |
| --------------- | ----------------------- |
| Debian / Ubuntu | apt                     |
| RHEL / Fedora   | yum                     |
| Alpine          | apk                     |
| Arch Linux      | pacman, yay             |
| Synology DSM 7  | Entware opkg, synopkg    |
| macOS           | Homebrew                |
| Cross-platform  | Cargo, pip, npm, Go, uv  |

### Synology DSM

For **64-bit Intel/AMD NAS models running DSM 7**, use the static Linux binary
attached to new [GitHub releases](https://github.com/butlerx/pets-configurator/releases).
This avoids depending on DSM's system glibc or a Rust installation on the NAS.
Each release includes `pets-x86_64-unknown-linux-musl.tar.gz` (containing the
`pets` executable) and a matching `.tar.gz.sha256` checksum file. Older releases
may not include these assets.

Download both files from the release page, or use GitHub CLI on your workstation
once a release with these assets is available:

```sh
gh release download --repo butlerx/pets-configurator \
  --pattern 'pets-x86_64-unknown-linux-musl.tar.gz*'
sha256sum -c pets-x86_64-unknown-linux-musl.tar.gz.sha256 && \
  tar -xzf pets-x86_64-unknown-linux-musl.tar.gz && \
  scp pets user@nas:/tmp/pets
```

Alternatively, use the repository's release task to build from source:

```sh
mise install rust zig cargo:cargo-zigbuild
mise run --skip-tools release:build x86_64-unknown-linux-musl
scp target/x86_64-unknown-linux-musl/release/pets user@nas:/tmp/pets
```

SSH into the NAS (enable SSH in DSM's Control Panel first), then place the binary
on a persistent volume. Replace `/volume1` if you use a different volume:

```sh
sudo mkdir -p /volume1/pets-bin /volume1/pets
sudo cp /tmp/pets /volume1/pets-bin/pets
sudo chmod 755 /volume1/pets-bin/pets
/volume1/pets-bin/pets --version
```

Put your configuration repository in `/volume1/pets`. For example:

```text
# pets: when=os:synology
# pets: destfile=/volume1/pets-managed/example.conf
# pets: package=opkg:curl
# pets: package=synopkg:Git
```

- **Entware:** install and configure Entware separately using its
  [Synology installation guide](https://github.com/Entware/Entware/wiki/Install-on-Synology-NAS).
  Pets uses `/opt/bin/opkg` when present. Refresh its package metadata with
  `sudo /opt/bin/opkg update` before the first sync; Pets does not refresh feeds
  or bootstrap Entware during discovery or preview. Package availability uses
  the local metadata, so stale feeds may require another update.
- **DSM packages:** `synopkg:Git` uses the internal, case-sensitive package ID,
  not its display name. Pets runs `/usr/syno/bin/synopkg install_from_server Git`,
  one package at a time. Configure any third-party sources in **Package Center →
  Settings → Package Sources** first. Native remote availability is resolved by
  the installer, not queried during preview. Packages requiring installation
  wizard input may still need manual setup in Package Center.
- Unprefixed packages use opkg when detected, otherwise synopkg on DSM. Explicit
  prefixes are recommended when a repository mixes the two package systems.
- Both installers require root. Run Pets as root for system configuration;
  opkg queries may also require root to access its lock/status data. Pets treats
  failed package queries as errors, not as evidence that a package is missing.
- `when=os:synology` (alias `os:dsm`) matches Linux systems with DSM's
  `/etc.defaults/synoinfo.conf` and `/usr/syno` paths. DSM also matches `os:linux`.
- Installed packages are left alone, including stopped DSM packages. This does
  not manage upgrades, removals, service state, or local `.spk` artifacts. Use
  explicit `post` commands for service actions when appropriate.

Preview using a PATH that also works for Entware tools and package scripts:

```sh
sudo env PATH=/opt/bin:/opt/sbin:/usr/syno/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin \
  /volume1/pets-bin/pets --conf-dir /volume1/pets --dry-run
```

Remove `--dry-run` to apply, or replace it with `--check` to check drift without
installing packages or deploying files. DSM may regenerate settings managed by
its Control Panel or Package Center; avoid overwriting those files blindly.
There is no DSM ACL-management support beyond existing POSIX ownership/mode
handling. Synology CLI behavior is based on
[documented community usage](https://github.com/SynoCommunity/spksrc/issues/3403);
the static build and CLI fixtures are tested on Linux, not on a physical NAS.
ARM NAS models need a different build target and are not covered by this recipe.

## Configuration directives

Directives are embedded as comments in your config files using `# pets:`. The
comment marker can be any of `#`, `;`, `//`, `--`, `"`, `!` or `%`, so the
modeline can be written in whatever comment syntax the file already uses:

```
# pets: symlink=~/.gitconfig
; pets: symlink=~/.config/polybar/config.ini
// pets: symlink=~/.prettierrc.js
" pets: symlink=~/.vimrc
! pets: symlink=~/.Xmodmap
```

A directive must start the line after optional whitespace, so a `pets:` mention
inside prose or code is ignored. Multiple directives can share a comma-separated
line or use separate lines:

```
# pets: destfile=/etc/ssh/sshd_config, owner=root, group=root, mode=0644
# pets: package=ssh
# pets: pre=/usr/sbin/sshd -t -f
# pets: post=/bin/systemctl reload ssh.service
```

A malformed directive reports its file and line number. That file is skipped
while other valid configuration files continue to be processed.

### Available directives

| Directive  | Description                                                                                                                                                                                                                                                   |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `destfile` | Destination path to copy the file to. Required unless `symlink` is used.                                                                                                                                                                                      |
| `symlink`  | Create a symbolic link at this path instead of copying.                                                                                                                                                                                                       |
| `owner`    | File owner (e.g. `root`).                                                                                                                                                                                                                                     |
| `group`    | File group (e.g. `staff`).                                                                                                                                                                                                                                    |
| `mode`     | Octal file permissions (e.g. `0644`).                                                                                                                                                                                                                         |
| `package`  | Package to install before deploying. Can be specified multiple times. Prefix with a package manager to override the default: `cargo:exa`, `yay:i3lock-color`, `npm:prettier`. npm packages are installed globally and may use scoped names or exact versions. |
| `pre`      | Validation command. Must exit 0 for the file to be deployed. The source file path is appended as an argument.                                                                                                                                                 |
| `post`     | Command to run after the file is deployed (e.g. restart a service).                                                                                                                                                                                           |
| `when`     | Conditional directive. File is only applied when all conditions match. Supports `hostname:<name>` and `os:linux` / `os:macos` / `os:synology` (`os:dsm`). Can be specified multiple times (AND logic).                                                                                   |

### Cross-platform package managers

Language-ecosystem package managers can be used on both Linux and macOS,
independently of the default system package manager:

| Prefix   | Install command            | Packages                  |
| -------- | -------------------------- | ------------------------- |
| `cargo:` | `cargo install`            | Rust CLI tools            |
| `pip:`   | `pip install`              | Python packages           |
| `npm:`   | `npm install --global`     | Global Node.js packages   |
| `go:`    | `go install`               | Go command packages       |
| `uv:`    | `uv tool install`          | Isolated Python CLI tools |

For example:

```text
# pets: package=cargo:bat
# pets: package=pip:pynvim
# pets: package=npm:prettier
# pets: package=go:github.com/junegunn/fzf@latest
# pets: package=go:golang.org/x/tools/cmd/goimports@v0.30.0
# pets: package=uv:ruff
# pets: package=uv:llm==0.23
```

Pets runs `go install <package>@<version>` (defaulting to `@latest` when omitted)
and `uv tool install <package>`, one tool at a time, without sudo. Go tools are
checked in `GOBIN`, or the first `GOPATH` entry's `bin` directory, using their Go
build metadata. uv tools are checked with `uv tool list`. Exact Go versions and
uv `==` pins are compared to installed versions; unpinned tools are left alone
once installed. `@latest` means install if missing, not upgrade on every sync.
Remote resolution and build errors are reported by the installers, not by a
separate package lookup during planning.

Package-manager executables must be on `PATH`, except for the standard DSM
paths documented above. Native `package` directives can
provision the Go and uv toolchains before their tools are installed in the same
run. Ensure tool installation directories are on your shell's `PATH`. To put
Go tools in the same user-local directory as uv:

```sh
GOBIN="$HOME/.local/bin" pets sync
```

### Sidecar files

For JSON, Markdown, binary files, and other formats that cannot contain a Pets
comment, place the directives in an adjacent `<filename>.petsfile` sidecar:

```text
settings.json
settings.json.petsfile
```

```text
# pets: symlink=~/.config/example/settings.json
```

Pets strips the `.petsfile` suffix and manages the adjacent `settings.json` as
the source. Sidecars support the same directives as inline configuration.

### Directory symlinks

To symlink an entire directory, create a file named exactly `.petsfile` inside
it with a `symlink` directive:

```text
# pets: symlink=~/.config/i3
```

The parent directory of `.petsfile` will be symlinked to the target.

### Repository resources

Add `.pets.toml` at the repository root for resources that do not belong to one
source file:

```toml
version = 1

[repository]
submodules = true

[[generated]]
kind = "completion"
shell = "zsh"
target = "zsh-completions/_pets"

[[package_sets]]
manager = "npm"
manifest = "package.json"
lockfile = "package-lock.json"
```

Repository resources are included in `sync`, `--dry-run`, `--check`, `list`, and
backup cleanup:

- `repository.submodules` initializes missing Git submodules and resets
  mismatched checkouts to their recorded commits.
- `generated` currently supports shell completions. Relative targets resolve
  from the repository root; `~/` targets resolve from the home directory.
- `package_sets` currently supports npm. Pets runs `npm ci` when a lockfile is
  configured, otherwise `npm install`, and reruns only when the manifest or
  lockfile changes or `node_modules` is missing.
- `python_environments` installs a Python version with uv and provisions a
  dedicated virtual environment before file deployment and post-hooks.

### Python environments

Declare Python versions and packages in `.pets.toml` to provision dedicated
virtual environments with uv:

```toml
version = 1

[[python_environments]]
path = "$XDG_DATA_HOME/my-app/python"
python = "3.12"
packages = ["requests==2.32.3"]
default = true
```

Pets runs `uv python install 3.12 --default`, creates the virtual environment if
missing, and installs its packages using `uv pip install --upgrade --python
<environment>/bin/python`. `default` is optional and defaults to `false`; only
one environment may select a default Python version.

Paths may be absolute, relative to the repository, or start with `~/`.
`$XDG_DATA_HOME/` uses that environment variable, falling back to
`~/.local/share/` when unset or empty. Python versions must be `major.minor` or
`major.minor.patch`. Packages may be names or exact `name==version` pins.

A successful installation is recorded inside the virtual environment. Later
syncs verify the Python version, installed packages, dependency consistency,
and requested default Python before skipping it. Missing packages, changed
pins, or a removed environment trigger reconciliation. Unpinned packages are
upgraded when reconciliation runs, not checked for newer remote releases on
every sync. Packages removed from the declaration are not uninstalled.

Changing Python versions recreates a previously Pets-managed virtual
environment, removing its contents. Pets refuses to clear an unmanaged
environment with a different Python version, follow a symlinked environment,
manage a non-virtualenv directory, or manage overlapping environment paths.
Use a dedicated directory; do not store unrelated files inside it.

Native package installs precede Go/uv tools and Python environments, and all
finish before file post-hooks run.

### Conditional deployment

Use `when` directives to apply files only on specific hosts or operating
systems. All conditions must match (AND logic). Files without `when` directives
are always applied.

```
# pets: destfile=/etc/apt/sources.list.d/custom.list
# pets: when=os:linux
# pets: when=hostname:webserver

deb http://example.com/repo stable main
```

Supported conditions:

| Condition         | Example                  | Matches when                                |
| ----------------- | ------------------------ | ------------------------------------------- |
| `hostname:<name>` | `when=hostname:myserver` | System hostname matches exactly             |
| `os:linux`        | `when=os:linux`          | Running on Linux                            |
| `os:macos`        | `when=os:macos`          | Running on macOS (also accepts `os:darwin`) |

### Backups

When updating an existing file, pets automatically creates a backup at
`<destfile>.pets-backup` before overwriting. This only happens on real runs, not
during `--dry-run` or `--check`.

Use `--no-backup` to disable this behaviour. Use `pets clean-backups` to remove
all existing backup files.

## Examples

The most common use case is managing dotfiles across machines. Store your config
files in a git repo, add `# pets:` directives, and run `pets` to symlink or copy
them into place.

See [sample_pet](./sample_pet) for a complete example.

### Shell configuration (symlink with packages)

```zsh
# pets: package=zsh
# pets: package=cargo:exa
# pets: package=npm:@biomejs/biome
# pets: package=npm:typescript@5.8.3
# pets: package=bat
# pets: symlink=~/.zshrc

fpath=(~/.zsh-completions $fpath)

alias ll='exa -la --git'
alias cat='bat --paging=never'
```

### Git configuration (mixed package managers)

```gitconfig
# pets: package=git, package=apt:gh, package=yay:github-cli
# pets: symlink=~/.gitconfig

[user]
    name = Your Name
    email = you@example.com
[push]
    default = simple
[pull]
    rebase = true
```

### Terminal emulator (platform-specific build deps)

```toml
# pets: package=cargo:alacritty
# pets: package=apt:cmake, package=apt:pkg-config, package=apt:libfreetype6-dev
# pets: symlink=~/.config/alacritty/alacritty.toml

[font]
size = 9.0

[window]
opacity = 0.95
```

### Directory symlink (neovim config)

Create a `.petsfile` inside the directory:

```
# pets: symlink=~/.config/nvim
# pets: package=ripgrep, package=perl
```

The entire directory is symlinked to `~/.config/nvim`.

### SSH server (destfile with validation)

```sshd
# pets: destfile=/etc/ssh/sshd_config, owner=root, group=root, mode=0644
# pets: package=ssh
# pets: pre=/usr/sbin/sshd -t -f
# pets: post=/bin/systemctl reload ssh.service
# pets: when=os:linux

PasswordAuthentication no
PubkeyAuthentication yes
PermitRootLogin no
```

### Linux-only window manager

```i3
# pets: package=yay:i3-wm, package=apt:i3
# pets: package=rofi, package=playerctl
# pets: symlink=~/.config/i3/config
# pets: when=os:linux

set $mod Mod4
bindsym $mod+Return exec alacritty
bindsym $mod+d exec rofi -show drun
```

### Docker compose deployment

```yaml
# pets: destfile=/opt/myapp/docker-compose.yml, owner=root, group=docker, mode=0640
# pets: package=docker.io
# pets: package=docker-compose
# pets: post=/usr/bin/docker-compose -f /opt/myapp/docker-compose.yml up -d
# pets: when=os:linux

services:
  web:
    image: nginx:alpine
    ports:
      - '80:80'
  cache:
    image: redis:alpine
```

### Systemd timer (scheduled backups)

Service unit:

```ini
# pets: destfile=/etc/systemd/system/backup.service, owner=root, group=root, mode=0644
# pets: post=/bin/systemctl daemon-reload
# pets: when=os:linux

[Unit]
Description=System backup service

[Service]
Type=oneshot
ExecStart=/usr/local/bin/backup.sh
```

Timer unit:

```ini
# pets: destfile=/etc/systemd/system/backup.timer, owner=root, group=root, mode=0644
# pets: post=/bin/systemctl daemon-reload
# pets: when=os:linux

[Unit]
Description=Run backup daily

[Timer]
OnCalendar=*-*-* 03:00:00
Persistent=true
```

## Development

### Prerequisites

- [Rust](https://rustup.rs/) 1.85+
- [prek](https://prek.j178.dev/)

### Setup

```bash
git clone https://github.com/butlerx/pets-configurator.git
cd pets-configurator
pre-commit install --hook-type pre-commit --hook-type commit-msg
cargo build
```

### Running checks

Prek handles formatting, linting, and commit message validation automatically.
To run all hooks manually:

```bash
pre-commit run --all-files
```

Or run individual tools:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Commits must follow [Conventional Commits](https://www.conventionalcommits.org/)
format (enforced by pre-commit).
