<div align="center">

<img src="assets/sasta-docker-logo.png" alt="Sasta Docker" width="260">

# Sasta Docker

**Docker, rebuilt in Rust. Same commands, a fraction of the weight.**

Real Linux containers, a desktop app, a Docker-compatible Engine API and Compose.
One small static binary. No always-running daemon.

<p>
  <a href="https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Bhavya-Dhanwani/DOCKER?style=for-the-badge&color=2d6cdf&label=release"></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-000000?style=for-the-badge&logo=rust&logoColor=white">
  <img alt="Platforms" src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux%20%C2%B7%20macOS-444?style=for-the-badge">
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT-3fb950?style=for-the-badge"></a>
</p>

<p>
  <a href="#benchmarks"><b>Benchmarks</b></a> &nbsp;&middot;&nbsp;
  <a href="#install"><b>Install</b></a> &nbsp;&middot;&nbsp;
  <a href="#how-to-use"><b>How to use</b></a> &nbsp;&middot;&nbsp;
  <a href="#features"><b>Features</b></a> &nbsp;&middot;&nbsp;
  <a href="#tech-stack"><b>Tech stack</b></a> &nbsp;&middot;&nbsp;
  <a href="#platforms"><b>Platforms</b></a> &nbsp;&middot;&nbsp;
  <a href="#testing"><b>Testing</b></a>
</p>

</div>

---

## Why Sasta Docker

<table>
<tr>
<td width="33%" valign="top">

### Still `docker`
The command is called `docker`, so your scripts, Dockerfiles and compose files keep working. The desktop app is `docker-gui`.

</td>
<td width="33%" valign="top">

### Light on RAM
No daemon. `--mem` is a hard cgroup cap with swap off, and the Linux engine is about 1.4 MB.

</td>
<td width="33%" valign="top">

### Light on SSD
Layers are stored once and shared. Container writes go to RAM by default, so nothing hits your disk unless you mount a volume.

</td>
</tr>
</table>

---

## Benchmarks

Sasta Docker against Docker Desktop 29.9.2, measured on the same PC: Windows 11 on a Snapdragon X (ARM64), 15.6 GB RAM, both engines running in WSL2, one after the other from a fresh `wsl --shutdown`. Lower is better in every chart. The numbers are in [`bench/`](bench) and `scripts/bench.ps1` repeats the test (`scripts/bench_charts.py` redraws the charts).

<table>
<tr>
<td><img src="bench/ram-idle.svg" alt="RAM used while idle" width="440"></td>
<td><img src="bench/ram-loaded.svg" alt="RAM with 20 containers" width="440"></td>
</tr>
<tr>
<td><img src="bench/ready.svg" alt="Engine ready after launch" width="440"></td>
<td><img src="bench/start.svg" alt="Start a container" width="440"></td>
</tr>
<tr>
<td><img src="bench/build.svg" alt="Build" width="440"></td>
<td><img src="bench/disk.svg" alt="VM disk" width="440"></td>
</tr>
<tr>
<td><img src="bench/install.svg" alt="Installed size" width="440"></td>
<td><img src="bench/pull.svg" alt="Pull" width="440"></td>
</tr>
<tr>
<td><img src="bench/start20.svg" alt="Start 20 containers" width="440"></td>
<td><img src="bench/remove20.svg" alt="Remove 20 containers" width="440"></td>
</tr>
<tr>
<td><img src="bench/compose.svg" alt="Compose up and down" width="440"></td>
<td><img src="bench/ps.svg" alt="docker ps" width="440"></td>
</tr>
</table>

| | Docker Desktop | Sasta Docker |
|---|---|---|
| RAM while idle (the VM plus the engine's own processes) | 2,736 MB | 612 MB |
| RAM with 20 nginx containers running | 3,396 MB | 855 MB |
| Engine ready after launch | 7.9 s | 1.9 s |
| Start a container (`run --rm alpine true`, median of 15) | 466 ms | 322 ms |
| Start 20 nginx containers | 7.9 s | 4.4 s |
| Remove 20 containers | 2.2 s | 4.0 s |
| Compose up + down (web + cache) | 2.1 s | 0.7 s |
| `docker ps` (median of 15) | 151 ms | 186 ms |
| Build, nothing cached / everything cached | 1.0 s / 0.6 s | 1.0 s / 0.3 s |
| Pull `nginx:alpine` + `redis:alpine` | 91.6 s | 21.7 s |
| VM disk file after the test | 2,414 MB | 344 MB |
| Installed size | 3,670 MB | 20 MB |

**Where Sasta Docker is not faster:** removing many containers at once and `docker ps` (by about 35 ms), and the build is a tie. Pulls depend on the internet connection of the moment: the first run on this PC had Docker Desktop at 21.7 s and Sasta Docker (one layer at a time then) at 37.4 s, this run had them at 91.6 s and 21.7 s, so do not read a winner into the pull numbers. After a pull, build or load, the command drops the VM's file cache so idle RAM falls back; the first read of the same files afterwards comes from disk again. Docker Desktop's idle RAM also moved between runs (4,492 MB in the first one, 2,736 MB in this one). Each number is one run on one machine, so treat the exact figures as an indication, not a guarantee. The engines were measured as installed with their default settings.

---

## Install

### One line

| OS | Command |
|---|---|
| **Linux** and **macOS** | `curl -fsSL https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.sh \| sh` |
| **Windows** (PowerShell) | `irm https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.ps1 \| iex` |
| **Windows** (CMD) | `powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.ps1 \| iex"` |

On Windows these commands download the installer without the browser, so Windows does not show its "Windows protected your PC" screen. The `.exe` is not code-signed (that costs money): if you download it in a browser and SmartScreen warns, click **More info**, then **Run anyway**.

### Which command: `docker` or `sdocker`

Every installer asks which command you want, and there are two choices:

| Choice | Meaning |
|---|---|
| `docker` | Sasta Docker answers to `docker`, so existing scripts, Dockerfiles and tools work unchanged. Replaces the `docker` command of a Docker Desktop on your PATH. Also adds `kubectl`. |
| `sdocker` | Use Sasta Docker next to a real Docker: `sdocker run alpine echo hello`. The desktop app is `sdocker-gui` on Linux and macOS, `docker-gui` on Windows. Also adds `skubectl`, which talks to the Sasta Docker cluster. |

The Windows installer shows it as a page; the Linux and macOS script asks in the terminal. To answer up front: `SASTA_CMD=sdocker` in front of the install command (Linux, macOS), or `$env:SASTA_CMD='sdocker'` before the PowerShell command, or `/CMDNAME=sdocker` for a silent Windows install. The examples below use `docker`.

### Or download

| OS | Download | What you get |
|---|---|---|
| **Windows** x64 | [SastaDocker-Setup-x64.exe](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/SastaDocker-Setup-x64.exe) | `docker` and `docker-gui` on your PATH, a Start menu shortcut, and an optional "set up the Linux engine now" step (needs WSL2). Per-user, no admin |
| **Windows** ARM64 | [SastaDocker-Setup-arm64.exe](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/SastaDocker-Setup-arm64.exe) | the same |
| **Linux** x86_64 | [sasta-docker-linux-x86_64.tar.gz](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/sasta-docker-linux-x86_64.tar.gz) | unpack, then `sudo ./install.sh` puts both programs in `/usr/local/bin` and adds a menu entry |
| **Linux** ARM64 | [sasta-docker-linux-aarch64.tar.gz](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/sasta-docker-linux-aarch64.tar.gz) | the same |
| **macOS** Apple silicon | [SastaDocker-macos-aarch64.pkg](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/SastaDocker-macos-aarch64.pkg) | both programs in `/usr/local/bin`; containers run in a small VM: `brew install lima`, then `docker vm init` |
| **macOS** Intel | [SastaDocker-macos-x86_64.pkg](https://github.com/Bhavya-Dhanwani/DOCKER/releases/latest/download/SastaDocker-macos-x86_64.pkg) | the same |

> **The Windows installer asks for two folders:** where to install the program, and where to keep images, containers and the Linux VM disk, which can grow to many GB (default `%LOCALAPPDATA%\rust-docker`; pick another drive if C: is small). For a silent install use `/DIR=... /DATADIR=...`. Uninstalling keeps the data folder.

<details>
<summary><b>Remove it</b></summary>

Windows: Settings → Apps → Sasta Docker. Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/install.sh | sh -s -- --uninstall
```
</details>

---

## How to use

### 1. First run

| OS | Do this once |
|---|---|
| **Linux** | nothing. Run as root (`sudo docker ...`), or as a normal user with `docker --rootless ...` |
| **Windows** | `docker vm init` (needs WSL2; sets up a small hidden Linux VM named `rust-docker`) |
| **macOS** | `brew install lima`, then `docker vm init` |

```sh
docker run alpine echo hello      # pulls alpine automatically, then runs it
docker-gui                        # the desktop app
```

### 2. Everyday commands

```sh
docker pull alpine
docker run --mem 64 --cpus 0.5 alpine echo hello          # hard RAM and CPU caps
docker run -d --name web -p 8080:80 -v ./site:/usr/share/nginx/html:ro nginx:alpine
docker ps
docker logs -f web
docker exec -it web sh
docker stop web && docker rm web
```

### 3. Build your own image

```sh
docker build -t myapp:1 .
docker run --rm -p 3000:3000 myapp:1
docker push myuser/myapp:1
```

### 4. Build for other CPUs and push

A PC with an ARM64 or an Intel CPU can build images for both, as `docker buildx` does:

```sh
docker buildx build --platform linux/amd64,linux/arm64 --push -t myuser/myapp:1 .
```

- Each platform is built in turn (programs of the other CPU run under qemu, switched on by itself, about 15 MB once) and the images are published as **one tag**: every machine that pulls `myuser/myapp:1` gets the image for its own CPU. `docker login` first for a private registry
- One foreign platform: `docker build --platform linux/amd64 -t app:1 .` stores `app:1--amd64` and keeps your own `app:1`; add `--push` to publish it as `app:1`
- Cross-compiling Dockerfiles work: `FROM --platform=$BUILDPLATFORM golang AS build` runs natively, `TARGETARCH` and `TARGETPLATFORM` are the target's
- Several platforms need `--push` (a local store keeps one image per name). Linux platforms only. Tested building `amd64` on an ARM64 PC; `arm64` on an Intel PC compiles but has not been run

### 5. Compose

```sh
docker compose up -d            # start everything in docker-compose.yml
docker compose ps
docker compose logs -f
docker compose down             # add -v to also remove volumes
```

Database data in named volumes survives `down` and `up`.

### 6. Desktop app

Run `docker-gui`. It shows containers with live RAM, disk and CPU bars, images, volumes, networks and a Live tab with every container side by side. You can pull, run, build, start, stop and read logs with clicks. Dark and light themes.

### 7. Kubernetes

A real cluster ([k3s](https://k3s.io), a certified Kubernetes), each node one container of this engine. Switch it on in the app's Kubernetes tab, or:

```sh
docker kubernetes enable                  # one node; adds the kubectl context "sasta-docker"
docker kubernetes enable --nodes 3        # control plane + 2 workers; also resizes a running cluster (1 to 10)
kubectl apply -f app.yaml                 # normal kubectl (`skubectl` with the sdocker choice)
docker build -t myapp:1 .                 # a pod that asks for myapp:1 gets it by itself
docker kubernetes deploy ./my-app         # build and apply a project that has a skaffold.yaml
docker kubernetes status
docker kubernetes disable                 # stop it, keep its data (`reset` deletes everything)
```

- **Services on localhost:** a `LoadBalancer` service answers on `127.0.0.1:<its port>` and a `NodePort` on `127.0.0.1:<node port>` within a few seconds, TCP and UDP (a port something else already uses is skipped). WSL and Lima pass only TCP out of their VM, so on Windows and macOS a small relay (`sasta-udp-relay`, started with the cluster) carries the datagrams; it ends a minute after the cluster is gone
- **Your images, as in Docker Desktop:** the cluster pulls images made on this engine (built, committed, imported) straight from it, so untagged images, `:latest` and `imagePullPolicy: Always` work, and a new pod gets the latest build. Names the engine only pulled from a registry come from that registry. `docker kubernetes load <image>` still copies one into the nodes by hand
- **A project with a `skaffold.yaml`:** `docker kubernetes deploy [folder] [--only image,...]` builds its images and applies its `rawYaml` manifests, without skaffold (its hooks, file sync and port forwarding are not run)
- **Networking:** nodes share their own engine network and find each other by name; pods talk across nodes through flannel, with cluster DNS; persistent volumes use k3s's local-path storage
- **Autoscaling and `kubectl top`:** metrics-server is on by default (`--no-metrics` turns it off), so a HorizontalPodAutoscaler works
- **Ingress, off by default:** `--ingress` installs [ingress-nginx](https://github.com/kubernetes/ingress-nginx) 1.15.1 on `127.0.0.1:80` and `:443`, the same one used on kind and Docker Desktop, so annotations behave the same (first time: about 120 MB). Its project stopped releasing in 2026; `--ingress=traefik` uses k3s's Traefik instead, which also reads `ingressClassName: nginx` but differs on some annotations. To change add-ons, `disable` first
- **Storage classes:** `gp2`, `gp3`, `standard` and `hostpath` exist next to k3s's `local-path`, all backed by local disk, so manifests written for AWS or Docker Desktop find their class
- **Cloud load balancers:** a `LoadBalancer` service works; cloud annotations (AWS and others) are ignored, as on Docker Desktop, and `EXTERNAL-IP` shows the node's address while the service answers on `127.0.0.1`
- **Version:** `--version v1.36.6` picks another Kubernetes release (default v1.37.2). Version and add-ons are remembered until `reset`; going back to an older release on existing data is not supported
- **Light:** measured idle on Windows ARM64 (without ingress): about 0.5-0.65 GB for the first node and about 250 MB for each worker (1.7 GB for five nodes). A new single-node cluster took 157 MB of disk, each worker about 110 MB. With both add-ons one node used about 1.2 GB of RAM and 1.7 GB of disk
- **After a restart of the PC or the VM:** the next `docker` command (or opening the app) starts the VM, and any container with a restart policy comes back, the cluster included. A container without one stays stopped. On a Linux machine the first `docker` command after a boot does the same
- The installers add `kubectl` (`skubectl` with the `sdocker` choice). It runs the official kubectl: one already on your PATH, otherwise a copy downloaded once from dl.k8s.io (about 55 MB, checksum checked). A kubectl that comes earlier on your PATH, such as Docker Desktop's, is used instead and works with this cluster too
- Your kubeconfig (`~/.kube/config`, or `KUBECONFIG`) keeps its other clusters; a copy of the old file is saved as `config.sasta-backup`
- Several nodes on one PC show how an app behaves across nodes; they do not protect against the PC failing
- Needs the rootful engine. Tested on Windows (ARM64, WSL2), by running the commands inside that Linux, and through the app. Compiled, but not run, for Intel Linux, Intel Windows and macOS

### 8. Other Docker tools

```sh
docker daemon --host unix:///tmp/docker.sock      # the Docker Engine API, for other tools
```

The real Docker CLI and the Docker SDK for Python work against it.

<details>
<summary><b>Keep WSL2's memory small (Windows)</b></summary>

The Linux engine runs in WSL2, which takes RAM from Windows. Cap it and let it give memory back with `%USERPROFILE%\.wslconfig`, then run `wsl --shutdown`:

```ini
[wsl2]
memory=3GB
[experimental]
autoMemoryReclaim=gradual
```
Without WSL2 the app runs in native mode and uses no VM memory at all.
</details>

---

## Features

<details open>
<summary><b>Containers</b></summary>

- `run` with `-d -it --name -e --env-file -v --mount -p -P --network --hostname --add-host --mem --cpus --pids-limit --restart --rm --entrypoint -w -u --health-* --cap-add/--cap-drop --security-opt --privileged --label --dns --init --read-only --ulimit --tmpfs --shm-size --volumes-from --stop-signal --stop-timeout --pull --platform`
- `ps`, `images`, `inspect`, `logs`, `exec` take Docker's options and print Docker-shaped output, including `--format` Go templates, `table`, `json` and `--filter`
- `info`, `events`, `create`, `diff`, `commit`, `export`, `import`, `port`, `attach`, `stop -s`, `kill -s`, `system prune`, `wait`, `top`, `rename`, `cp`, `stats`, `update`
- `rm`, `stop`, `start`, `restart`, `kill`, `pause`, `unpause`, `rmi` take several names
- Restart policies and healthchecks; containers get `HOME` and `PATH` like Docker's
</details>

<details>
<summary><b>Images and builds</b></summary>

- `pull`, `push`, `login`, `tag`, `rmi`, `save`/`load`, `prune`, `search`, `history`, `image inspect`; pull by digest, zstd layers, resumable pushes, credential helpers
- `build`: multi-stage, `.dockerignore`, `--target`, `--build-arg`, `--no-cache`, `COPY --from/--chown/--chmod`, wildcards, `ADD` from a URL or archive, `RUN --mount`, heredocs, `HEALTHCHECK`, `ONBUILD`, content-hash layer cache. `buildx build` works as an alias
- Layers are stored once and shared between images
</details>

<details>
<summary><b>Networking and storage</b></summary>

- A bridge with one veth per container and NAT to the internet; IPv6 inside the bridge
- `-p [ip:]host:container[/tcp|udp]`, port ranges, `--network bridge|host|none`
- User-defined networks with container-name DNS and aliases; `network create --subnet`, `connect`, `disconnect`
- Named volumes and bind mounts
</details>

<details>
<summary><b>Compose</b></summary>

- `up`, `down`, `ps`, `logs`, `config`, `build`, `exec`, `run`, `stop`, `start`, `restart`, `kill`, `pause`, `rm`, `pull`, `push`, `top`, `port`, `images`, `ls`, `cp`, `events`, `create`
- Several `-f` files and the automatic override file, profiles, `--env-file`, `secrets:` and `configs:`, `env_file`, `${VAR:-default}`, `.env`, YAML anchors, long-form volumes and ports, healthchecks and `depends_on`
- `compose watch` is not supported
</details>

<details>
<summary><b>Swarm-lite (single node)</b></summary>

- `swarm init|leave`, `service create|ls|ps|logs|scale|update|rollback|rm`, `stack deploy|ls|ps|rm|config`, `node`, `secret`, `config`
- Replicas, rolling updates and round-robin load balancing of published ports
- More than one node (`swarm join`) is not supported
</details>

<details>
<summary><b>Kubernetes (1 to 10 nodes)</b></summary>

- `kubernetes enable|status|load|disable|reset|kubeconfig` and `kubectl`, plus a tab in the desktop app
- LoadBalancer and NodePort services on localhost; deployments, cluster DNS and local-path storage from k3s
</details>

<details>
<summary><b>Rootless mode (Linux)</b></summary>

- `docker --rootless ...` runs without root: user namespaces, its own layer store, networking through `slirp4netns` or `pasta`, TCP and UDP `-p`
- `build` works rootless too. Containers on one user-defined network share a network namespace, so they share one set of ports
</details>

<details>
<summary><b>Security (Linux)</b></summary>

- Docker's default capability set, a seccomp denylist, `no_new_privs`, `USER` honoured, hardening re-applied by `exec`
</details>

<details>
<summary><b>Any image works</b></summary>

`docker run <image>` pulls from Docker Hub or any registry when needed. Intel-only (x86-64) images run on ARM64 machines through built-in emulation (about 6 times slower than native on a CPU-bound test); on Intel and AMD PCs they run natively.

**43 images run and checked:** alpine, ubuntu, debian, busybox, fedora, kali, archlinux · node, python, golang, rust, php, ruby, java, .NET · nginx, httpd, caddy, traefik, haproxy · postgres, mysql, mariadb, mongo, redis, memcached, cassandra, couchdb, influxdb · rabbitmq, nats, redpanda, mosquitto · wordpress, ghost, grafana, prometheus, vault, registry, mailhog, adminer · jenkins, gitea

**128 images in the app's "Add image" window:** several versions of Node, Python, PHP, Java, PostgreSQL and more. The 43 above were run on this engine; each of the others was checked to exist on Docker Hub but not run.

- **Any other image:** search Docker Hub from the same window, or run `docker search <term>`
- **Your own list:** press "Save to my list" in the window, or run `docker catalog add ghcr.io/org/app:1 "my app"` (`docker catalog` lists them, `docker catalog rm <image>` removes one)
- **Private registries:** use "Connect a registry" in the window, or `docker login <server>`

**Languages checked** (compile and run a program in each): Python, Node.js, Bun, Deno, Go, Rust, Java, PHP, Ruby, Perl, C, C++, Lua, Elixir, .NET, R, Haskell, Kotlin
</details>

---

## Tech stack

<table>
<tr><th align="left">Area</th><th align="left">What is used</th></tr>
<tr><td><b>Language</b></td><td>
<img alt="Rust" src="https://img.shields.io/badge/Rust-edition%202024-000000?logo=rust&logoColor=white"> Cargo workspace of four crates, static musl binaries, <code>opt-level=z</code> + LTO + strip
</td></tr>
<tr><td><b>Desktop app</b></td><td>
<img alt="egui" src="https://img.shields.io/badge/egui%20%2F%20eframe-0.31-2d6cdf"> <img alt="OpenGL" src="https://img.shields.io/badge/OpenGL-glow-5586A4?logo=opengl&logoColor=white"> immediate-mode GUI, X11 and Wayland on Linux
</td></tr>
<tr><td><b>Containers (Linux)</b></td><td>
<img alt="Linux" src="https://img.shields.io/badge/Linux-kernel%20features-FCC624?logo=linux&logoColor=black"> namespaces (PID, mount, UTS, IPC, net, user), <code>pivot_root</code>, cgroup v2, overlayfs, seccomp, capabilities
</td></tr>
<tr><td><b>Networking</b></td><td>
Pure-Rust netlink and nftables, bridge + veth pairs, NAT, <code>slirp4netns</code> / <code>pasta</code> for rootless
</td></tr>
<tr><td><b>Images and registries</b></td><td>
<img alt="OCI" src="https://img.shields.io/badge/OCI-images-262261?logo=opencontainersinitiative&logoColor=white"> Docker Registry HTTP API v2, manifests and layers, zstd and gzip, <code>curl</code> for transfers
</td></tr>
<tr><td><b>Compatibility</b></td><td>
Docker Engine API over a Unix socket or TCP, Docker CLI options and Go-template <code>--format</code>, Compose file format, Dockerfile syntax
</td></tr>
<tr><td><b>Windows</b></td><td>
<img alt="WSL2" src="https://img.shields.io/badge/WSL2-hidden%20distro-0078D4?logo=windows&logoColor=white"> a hidden WSL2 distro runs the Linux engine; Job Objects for the native fallback; <img alt="Inno Setup" src="https://img.shields.io/badge/Inno%20Setup-6-3B6EA5"> installer
</td></tr>
<tr><td><b>macOS</b></td><td>
<img alt="Lima" src="https://img.shields.io/badge/Lima-VM-000000?logo=apple&logoColor=white"> Lima VM, <code>pkgbuild</code> packages
</td></tr>
<tr><td><b>Emulation</b></td><td>
<img alt="QEMU" src="https://img.shields.io/badge/QEMU-user--mode-FF6600?logo=qemu&logoColor=white"> qemu-user through <code>binfmt_misc</code> for Intel images on ARM
</td></tr>
<tr><td><b>Build and release</b></td><td>
<img alt="GitHub Actions" src="https://img.shields.io/badge/GitHub%20Actions-release-2088FF?logo=githubactions&logoColor=white"> builds Windows (x64, ARM64), Linux (x64, ARM64) and macOS (Intel, Apple silicon) installers, plus one-line <code>install.sh</code> and <code>install.ps1</code>
</td></tr>
<tr><td><b>Data formats</b></td><td>
JSON (<code>serde</code>), YAML, TOML, tar
</td></tr>
</table>

---

## Platforms

| OS | How containers run |
|---|---|
| **Linux** | Native: namespaces, cgroup v2, overlayfs, `pivot_root`. Run as root, or rootless. |
| **Windows** | The same engine inside a small hidden WSL2 distro: `docker vm init` once, then use the CLI as on Linux (`docker run -v C:\data:/data ...` works; paths are translated). **Without WSL2** the app still runs in native mode: `docker run <folder> <program>` runs a Windows program under a Job Object with memory and CPU caps. |
| **macOS** | The same engine in a Lima VM. The engine has run on Linux and macOS (the author's own runs). Kubernetes, multi-platform builds and the newest changes have not been run on a Mac yet |

---

## Testing

| Platform | State |
|---|---|
| Windows ARM64 | tested end to end, including Kubernetes and the app |
| Linux (inside WSL2, ARM64) | the end-to-end suites below pass; run in an isolated test container, where only the "no leftover mounts" check cannot pass |
| Linux, macOS | the engine runs (author's own runs); Kubernetes and multi-platform builds not yet run there |
| Windows Intel/AMD | the installer builds and the program runs under emulation on ARM; not yet tried on an Intel PC |

- Unit tests for every crate: `cargo test --workspace`
- End-to-end suites in `scripts/` (Linux, run as root, offline): containers, networking (TCP/UDP/IPv6/subnets), user-defined networks, builds, security, registry, save/load, compose, terminals and healthchecks, Swarm-lite, Engine API, rootless
- `scripts/e2e-realcli.sh` runs the real Docker CLI against our daemon; `scripts/e2e-sdk.sh` runs the Docker SDK for Python
- `scripts/e2e-vm.ps1` checks Windows to the Linux VM
- `scripts/live-images.sh` and `scripts/live-languages.sh` pull and run the images and languages listed above
- `scripts/build-all-projects.ps1` builds every Dockerfile and compose file under a folder and prints one PASS/FAIL line each
- Every tab, dialog and button of the desktop app was clicked through on Windows

## Build from source

```powershell
scripts\build.ps1    # tests, then the Windows CLI + GUI and the Linux engine (docker-linux-<arch>)
```
```sh
cargo build --release -p docker-cli --target x86_64-unknown-linux-musl     # or aarch64-unknown-linux-musl
```

---

<div align="center">

MIT licensed, see [LICENSE](LICENSE) &nbsp;·&nbsp; progress log: [ROADMAP.md](ROADMAP.md)

<sub>Made by <a href="https://github.com/Bhavya-Dhanwani">Bhavya Dhanawani</a></sub>

</div>
