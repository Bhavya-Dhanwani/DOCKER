/** The pretend engine behind the page's terminal: a line goes in, what it prints and what is running come out. */
export type Box = { name: string; image: string; ports: string; up: boolean };
export type Machine = { boxes: Box[]; born: number };
export type Reply = { out: string[]; machine: Machine; clear?: boolean };

export const START: Machine = { boxes: [], born: 0 };
export const MAX = 10; // as many as fit on the whale
const NAMES = ['sasta_whale', 'jugaadu_crate', 'chill_port', 'thrifty_fin', 'light_deck', 'desi_anchor', 'cool_shades', 'tiny_tide', 'free_cargo', 'happy_hull'];
const COMPOSE: Box[] = [
  { name: 'shop-web-1', image: 'nginx:alpine', ports: '0.0.0.0:8080->80/tcp', up: true },
  { name: 'shop-cache-1', image: 'redis:alpine', ports: '6379/tcp', up: true },
  { name: 'shop-db-1', image: 'postgres:16-alpine', ports: '5432/tcp', up: true },
];
const FULL = `The whale is full: ${MAX} containers is all this web page can carry. The real one has no such limit.`;

const HELP = [
  'Try one of these:',
  '  docker run -d --name web -p 8080:80 nginx:alpine',
  '  docker run alpine echo hello',
  '  docker ps',
  '  docker compose up -d',
  '  docker compose down',
  '  docker kubernetes enable --nodes 3',
  '  docker try n8n',
  '  docker stop web && docker rm web',
  '  docker rm -f $(docker ps -aq)',
  '  clear',
];

const pad = (cells: string[], widths: number[]) => cells.map((c, i) => c.padEnd(widths[i]!)).join('  ').trimEnd();

function table(boxes: Box[]) {
  const rows = [['NAMES', 'IMAGE', 'STATUS', 'PORTS'], ...boxes.map((b) => [b.name, b.image, b.up ? 'Up a moment' : 'Exited (0)', b.up ? b.ports : ''])];
  const widths = [0, 1, 2, 3].map((i) => Math.max(...rows.map((r) => r[i]!.length)));
  return rows.map((r) => pad(r, widths));
}

function add(m: Machine, fresh: Box[], out: string[]): Reply {
  const kept = m.boxes.filter((b) => !fresh.some((f) => f.name === b.name));
  if (kept.length + fresh.length > MAX) return { out: [FULL], machine: m };
  return { out, machine: { boxes: [...kept, ...fresh], born: m.born + 1 } };
}

function run(args: string[], m: Machine): Reply {
  const VALUED = new Set(['--name', '-p', '-v', '-e', '--mem', '--cpus', '--network', '--restart', '-w', '-u', '--platform']);
  let [name, ports, detached] = ['', '', false];
  let i = 0;
  for (; i < args.length && args[i]!.startsWith('-'); i++) {
    const [flag, inline] = args[i]!.split('=');
    const value = VALUED.has(flag!) ? (inline ?? args[++i] ?? '') : '';
    if (flag === '--name') name = value;
    if (flag === '-p') ports = value;
    if (/^-[a-z]*d[a-z]*$/.test(flag!) || flag === '--detach') detached = true;
  }
  const image = args[i];
  if (!image) return { out: ['docker: "run" needs an image, for example: docker run alpine echo hello'], machine: m };
  const cmd = args.slice(i + 1);
  if (name && m.boxes.some((b) => b.name === name)) return { out: [`docker: the name "${name}" is already in use`], machine: m };
  if (!detached) {
    if (cmd[0] === 'echo') return { out: [cmd.slice(1).join(' ').replace(/^["']|["']$/g, '')], machine: m };
    return { out: [`${image} ran and left. Add -d to keep it on the whale.`], machine: m };
  }
  const [host, inner] = ports.split(':');
  const box: Box = { name: name || NAMES[m.born % NAMES.length]! + (m.born >= NAMES.length ? m.born : ''), image, ports: inner ? `0.0.0.0:${host}->${inner}/tcp` : '', up: true };
  const id = [...`${box.name}${image}${m.born}`].reduce((h, c) => (Math.imul(h, 31) + c.charCodeAt(0)) >>> 0, 7);
  return add(m, [box], [(id.toString(16) + (id * 7).toString(16)).padEnd(12, '0').slice(0, 12)]);
}

function some(m: Machine, names: string[], act: (b: Box) => Box | null | string): Reply {
  if (!names.length) return { out: ['docker: which container? Give its name, see docker ps'], machine: m };
  const out: string[] = [];
  let boxes = m.boxes;
  for (const n of names) {
    const box = boxes.find((b) => b.name === n);
    const did = box ? act(box) : `No such container: ${n}`;
    if (typeof did === 'string') out.push(did);
    else {
      boxes = boxes.flatMap((b) => (b === box ? (did ? [did] : []) : [b]));
      out.push(n);
    }
  }
  return { out, machine: { ...m, boxes } };
}

function one(line: string, m: Machine): Reply {
  const words = line.trim().split(/\s+/);
  if (words[0] === 'sudo') words.shift();
  const [cmd, ...rest] = words;
  if (cmd === 'clear') return { out: [], machine: m, clear: true };
  if (cmd === 'help' || (cmd === 'docker' && (!rest.length || /^(--)?help$/.test(rest[0]!)))) return { out: HELP, machine: m };
  if (cmd !== 'docker' && cmd !== 'sdocker') return { out: [`${cmd}: not on this whale. Type help.`], machine: m };
  const [verb, ...args] = rest;
  switch (verb) {
    case 'run':
      return run(args, m);
    case 'ps': {
      const all = args.some((a) => /^-\w*a/.test(a));
      const shown = m.boxes.filter((b) => all || b.up);
      return { out: args.some((a) => /^-\w*q/.test(a)) ? shown.map((b) => b.name) : table(shown), machine: m };
    }
    case 'stop':
      return some(m, args, (b) => ({ ...b, up: false }));
    case 'start':
      return some(m, args, (b) => ({ ...b, up: true }));
    case 'rm': {
      const force = args.includes('-f');
      const all = args.join(' ').includes('$(docker ps -aq)');
      const names = args.filter((a) => !a.startsWith('-'));
      if (all && !m.boxes.length) return { out: ['Nothing to remove. The whale is already light.'], machine: m };
      return some(m, all ? m.boxes.map((b) => b.name) : names, (b) => (b.up && !force ? `${b.name} is running: stop it first, or use rm -f` : null));
    }
    case 'compose': {
      const what = args.find((a) => /^(up|down|ps)$/.test(a));
      if (what === 'up') return add(m, COMPOSE, COMPOSE.map((b) => ` Container ${b.name}  Started`));
      if (what === 'ps') return { out: table(m.boxes.filter((b) => b.name.startsWith('shop-'))), machine: m };
      if (what === 'down') {
        const gone = m.boxes.filter((b) => b.name.startsWith('shop-'));
        return { out: gone.length ? gone.map((b) => ` Container ${b.name}  Removed`) : ['Nothing to take down.'], machine: { ...m, boxes: m.boxes.filter((b) => !gone.includes(b)) } };
      }
      return { out: ['Here: docker compose up -d, ps or down'], machine: m };
    }
    case 'init':
      return { out: ['There is no project in this web page. Run it in one of yours.'], machine: m };
    case 'try': {
      const app = args.find((a) => !a.startsWith('-'));
      if (!app || /^(add|ls|search|stop|rm)$/.test(app)) return { out: ['Here: docker try n8n, or any other app of the marketplace'], machine: m };
      const name = `try-${app.replace(/\/+$/, '').split('/').pop()}`;
      return add(m, [{ name, image: app, ports: '', up: true }], [`${app} is running. The real one opens it in your browser,`, 'and Ctrl+C deletes it with its data.']);
    }
    case 'kubernetes': {
      if (args[0] === 'disable') return { out: ['Cluster stopped, its data is kept.'], machine: { ...m, boxes: m.boxes.filter((b) => !b.name.startsWith('sasta-k8s')) } };
      if (args[0] !== 'enable') return { out: ['Here: docker kubernetes enable --nodes 3, or disable'], machine: m };
      const n = Number(args[args.indexOf('--nodes') + 1]) || 1;
      if (n < 1 || n > 10 || !Number.isInteger(n)) return { out: ['A cluster has 1 to 10 nodes.'], machine: m };
      const nodes = Array.from({ length: n }, (_, i) => ({ name: `sasta-k8s-${i + 1}`, image: 'k3s', ports: '', up: true }));
      const rest = { ...m, boxes: m.boxes.filter((b) => !b.name.startsWith('sasta-k8s')) };
      const r = add(rest, nodes, [...nodes.map((b, i) => `${b.name}  ${i ? 'worker' : 'control plane'}  Ready`), 'kubectl context "sasta-docker" added']);
      return r.machine === rest ? { ...r, machine: m } : r;
    }
    case 'version':
    case '--version':
    case '-v':
      return { out: ['Sasta Docker 1.0.2, written in Rust'], machine: m };
    case 'desktop':
      return { out: ['That one is 3,670 MB. This one is 20.'], machine: m };
    default:
      return { out: [`"docker ${verb}" works in the real one, not in this web page. Type help.`], machine: m };
  }
}

/** Runs a line, `a && b` included. */
export function exec(line: string, m: Machine): Reply {
  let reply: Reply = { out: [], machine: m };
  for (const part of line.split('&&').filter((p) => p.trim())) {
    const r = one(part, reply.machine);
    reply = { out: r.clear ? [] : [...reply.out, ...r.out], machine: r.machine, clear: reply.clear || r.clear };
  }
  return reply;
}
