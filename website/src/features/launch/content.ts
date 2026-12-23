/** Every fact on the page. The figures are the ones in the repository's README and bench/. */
export const REPO = 'https://github.com/Bhavya-Dhanwani/DOCKER';
export const MARKET = 'https://marketplace.sastadocker.bhavyadhanwani.dev';
export const AUTHOR = 'https://www.bhavyadhanwani.dev';
const RAW = 'https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main';
const LATEST = `${REPO}/releases/latest/download`;

export const LINKS = [
  { href: '#weight', label: 'Weight' },
  { href: '#try', label: 'Try it' },
  { href: '#new', label: 'New' },
  { href: '#marketplace', label: 'Marketplace' },
  { href: '#app', label: 'The app' },
  { href: '#inside', label: 'Inside' },
];

/** In MB: Docker Desktop, then Sasta Docker. */
export const WEIGHTS = [
  { name: 'RAM, idle', theirs: 2736, ours: 612 },
  { name: 'RAM, 20 containers running', theirs: 3396, ours: 855 },
  { name: 'Disk, after the same work', theirs: 2414, ours: 344 },
  { name: 'Installed size', theirs: 3670, ours: 20 },
];

export type Line = { what: string; theirs: string; ours: string; note?: string };
export const BILL: Line[] = [
  { what: 'Engine ready after launch', theirs: '7.9 s', ours: '1.9 s' },
  { what: 'Start a container', theirs: '466 ms', ours: '322 ms' },
  { what: 'Start 20 containers', theirs: '7.9 s', ours: '4.4 s' },
  { what: 'Compose, up and down', theirs: '2.1 s', ours: '0.7 s' },
  { what: 'Build, all cached', theirs: '0.6 s', ours: '0.3 s' },
  { what: 'Build, nothing cached', theirs: '1.0 s', ours: '1.0 s', note: 'A tie' },
  { what: 'Remove 20 containers', theirs: '2.2 s', ours: '4.0 s', note: 'Docker Desktop wins' },
  { what: 'docker ps', theirs: '151 ms', ours: '186 ms', note: 'Docker Desktop wins' },
  { what: 'Kubernetes, 4 idle nodes', theirs: '5,473 MB', ours: '2,194 MB' },
  { what: 'Kubernetes, back after a restart', theirs: '45.8 s', ours: '8.3 s' },
];

export const TRY = [
  'docker run -d --name web -p 8080:80 nginx:alpine',
  'docker compose up -d',
  'docker ps',
  'docker kubernetes enable --nodes 3',
  'docker try n8n',
  'docker rm -f $(docker ps -aq)',
];

/** The apps that come with the marketplace: marketplace/apps.yaml. */
export const SHELF = [
  { name: 'n8n', what: 'Connect apps and automate work without much code' },
  { name: 'aws', what: 'Practise S3, DynamoDB and SQS on your own computer, without an account' },
  { name: 'wordpress', what: 'WordPress with its database, ready to set up' },
  { name: 'code', what: 'VS Code in the browser' },
  { name: 'postgres', what: 'PostgreSQL with a web page to look inside' },
  { name: 'mongo', what: 'MongoDB with a web page to look inside' },
  { name: 'pdf', what: 'Merge, split, convert and sign PDFs' },
  { name: 'excalidraw', what: 'A whiteboard with hand-drawn looks' },
  { name: 'gitea', what: 'Your own small GitHub' },
  { name: 'grafana', what: 'Dashboards for numbers of any kind' },
  { name: 'nocodb', what: 'A database that looks like a spreadsheet' },
  { name: 'uptime', what: 'Watches your websites and tells you when one is down' },
  { name: 'drawio', what: 'Draw diagrams and flowcharts' },
  { name: 'mailpit', what: 'A fake mail server that shows every mail your app sends' },
  { name: 'memos', what: 'Quick notes, on your own computer' },
  { name: 'it-tools', what: '80 small tools for developers in one page' },
];

/** The app's screens (public/media/app-*.webp), and for each point the middle of what to look at (in %) and how close. */
export const APP = [
  { name: 'Everything at once', what: 'Containers, images, volumes and networks down one side. Dark and light.', shot: 'containers', x: 50, y: 50, zoom: 1 },
  { name: 'Live numbers', what: 'RAM, CPU and disk for every container, drawn while it runs.', shot: 'live', x: 0, y: 0, zoom: 1.4 },
  { name: 'One click each', what: 'Pause, stop, restart, read the logs, open a shell.', shot: 'containers', x: 25, y: 20, zoom: 1.9 },
  { name: 'Kubernetes too', what: 'Switch on a cluster of 1 to 10 nodes from its own tab.', shot: 'kubernetes', x: 0, y: 0, zoom: 1.5 },
];

export const INSIDE = [
  { name: 'Containers', clip: 'containers', what: 'Namespaces, cgroup v2 and overlayfs. Memory limits are a hard cap, with swap off.' },
  { name: 'Builds', clip: 'builds', what: 'Multi-stage, RUN mounts, a cache that goes by content, and Intel and ARM images under one tag.' },
  { name: 'Compose', clip: 'compose', what: 'Profiles, secrets, healthchecks, several files at once. Only compose watch is missing.' },
  { name: 'Networks', clip: 'networks', what: 'Containers find each other by name. Port ranges, TCP and UDP.' },
  { name: 'Kubernetes', clip: 'kubernetes', what: 'A real k3s cluster where every node is one container. Tested on Windows so far.' },
  { name: 'Any image', clip: 'images', what: '43 popular images run and checked. Intel-only ones run on ARM by emulation, slower.' },
  { name: 'Engine API', clip: 'api', what: "Docker's own CLI and its Python SDK can talk to it." },
];

const SH = `curl -fsSL ${RAW}/install.sh | sh`;
export const SYSTEMS = [
  {
    name: 'Windows',
    where: 'Paste into PowerShell',
    command: `irm ${RAW}/install.ps1 | iex`,
    note: 'Runs on WSL2. If Windows does not have it yet, the installer adds it and asks for a restart.',
    files: [
      { name: 'x64 .exe', cpu: 'x86', href: `${LATEST}/SastaDocker-Setup-x64.exe` },
      { name: 'ARM64 .exe', cpu: 'arm', href: `${LATEST}/SastaDocker-Setup-arm64.exe` },
    ],
  },
  {
    name: 'macOS',
    where: 'Paste into Terminal',
    command: SH,
    note: 'Adds a small Linux VM through Lima. Quit the app and the VM stops too.',
    files: [
      { name: 'Apple silicon .pkg', cpu: 'arm', href: `${LATEST}/SastaDocker-macos-aarch64.pkg` },
      { name: 'Intel .pkg', cpu: 'x86', href: `${LATEST}/SastaDocker-macos-x86_64.pkg` },
    ],
  },
  {
    name: 'Linux',
    where: 'Paste into a terminal',
    command: SH,
    note: 'No VM at all. Run it with sudo, or as yourself with docker --rootless.',
    files: [
      { name: 'x86_64 .tar.gz', cpu: 'x86', href: `${LATEST}/sasta-docker-linux-x86_64.tar.gz` },
      { name: 'ARM64 .tar.gz', cpu: 'arm', href: `${LATEST}/sasta-docker-linux-aarch64.tar.gz` },
    ],
  },
];

