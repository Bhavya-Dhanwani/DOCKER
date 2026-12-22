import * as THREE from 'three';

/**
 * The logo's whale as a solid. Its outline is traced from assets/mark.png: every number below is a
 * pixel of that drawing (enlarged to 1080 wide), and P() turns it into the scene's units, 100 px each.
 */
const X0 = 520;
const Y0 = 560;
const P = (x: number, y: number) => new THREE.Vector2((x - X0) / 100, (Y0 - y) / 100);

/** Cuts through the body from nose to tail: where, its top, its bottom, half its thickness. */
const CUTS = [
  [94, 448, 448, 0],
  [96, 424, 480, 52],
  [103, 405, 522, 84],
  [120, 393, 580, 112],
  [150, 388, 638, 136],
  [200, 387, 690, 156],
  [300, 388, 746, 172],
  [400, 391, 773, 174],
  [480, 396, 776, 168],
  [560, 402, 766, 154],
  [640, 411, 738, 130],
  [700, 421, 706, 106],
  [760, 432, 655, 78],
  [800, 430, 602, 56],
  [835, 412, 538, 40],
  [860, 408, 490, 28],
  [876, 448, 448, 0],
];
const N = 2.5; // how square a cut is: 2 is an ellipse

const at = (t: number, k: number) => {
  // Catmull-Rom through the cuts
  const i = Math.min(CUTS.length - 2, Math.floor(t));
  const f = t - i;
  const [a, b, c, d] = [i - 1, i, i + 1, i + 2].map((n) => CUTS[Math.min(CUTS.length - 1, Math.max(0, n))]![k]!);
  return 0.5 * (2 * b! + (c! - a!) * f + (2 * a! - 5 * b! + 4 * c! - d!) * f * f + (3 * b! - a! - 3 * c! + d!) * f ** 3);
};

/** How far out the body's side is at a pixel of the drawing. */
function side(x: number, y: number) {
  let i = CUTS.findIndex((c) => c[0]! > x) - 1;
  if (i < 0) i = CUTS.length - 2;
  const t = i + (x - CUTS[i]![0]!) / (CUTS[i + 1]![0]! - CUTS[i]![0]!);
  const [top, bot, w] = [at(t, 1), at(t, 2), at(t, 3)];
  const n = Math.min(0.98, Math.abs((y - (top + bot) / 2) / ((bot - top) / 2)));
  return (w * (1 - n ** N) ** (1 / N)) / 100;
}

function bodyGeometry() {
  const [LONG, ROUND] = [150, 72];
  const pos: number[] = [];
  const col: number[] = [];
  const idx: number[] = [];
  for (let i = 0; i <= LONG; i++) {
    const t = (i / LONG) * (CUTS.length - 1);
    const [x, top, bot, w] = [at(t, 0), at(t, 1), at(t, 2), Math.max(0, at(t, 3))];
    for (let j = 0; j <= ROUND; j++) {
      const a = (j / ROUND) * Math.PI * 2;
      const [c, s] = [Math.cos(a), Math.sin(a)];
      const y = (top + bot) / 2 - (Math.sign(c) * Math.abs(c) ** (2 / N) * (bot - top)) / 2;
      const p = P(x, y);
      pos.push(p.x, p.y, (Math.sign(s) * Math.abs(s) ** (2 / N) * w) / 100);
      // the logo's grey swoosh along the belly
      const swoosh = 770 - 0.0009 * Math.max(0, x - 375) ** 2 - 0.05 * (x - 375);
      const shade = 1 - 0.36 * THREE.MathUtils.smoothstep(y, swoosh - 5, swoosh + 5) * (x > 372 ? 1 : 0);
      col.push(shade, shade, shade);
      if (i < LONG && j < ROUND) {
        const k = i * (ROUND + 1) + j;
        idx.push(k, k + 1, k + ROUND + 1, k + 1, k + ROUND + 2, k + ROUND + 1);
      }
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('color', new THREE.Float32BufferAttribute(col, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  // the ring closes on itself: give its first and last points one normal, or a seam shows on top
  const n = g.attributes.normal as THREE.BufferAttribute;
  for (let i = 0; i <= LONG; i++) {
    const [a, b] = [i * (ROUND + 1), i * (ROUND + 1) + ROUND];
    const v = new THREE.Vector3(n.getX(a) + n.getX(b), n.getY(a) + n.getY(b), n.getZ(a) + n.getZ(b)).normalize();
    n.setXYZ(a, v.x, v.y, v.z);
    n.setXYZ(b, v.x, v.y, v.z);
  }
  return g;
}

const ROOT = P(838, 440); // the tail wags around here

function tailGeometry() {
  const s = new THREE.Shape();
  const p = (x: number, y: number) => {
    const v = P(x, y).sub(ROOT);
    return [v.x, v.y] as const;
  };
  s.moveTo(...p(868, 462));
  s.lineTo(...p(812, 432));
  s.bezierCurveTo(...p(776, 400), ...p(768, 330), ...p(821, 268));
  s.bezierCurveTo(...p(862, 292), ...p(886, 325), ...p(881, 366));
  s.bezierCurveTo(...p(930, 350), ...p(985, 354), ...p(1028, 376));
  s.bezierCurveTo(...p(1000, 440), ...p(940, 470), ...p(868, 462));
  const g = new THREE.ExtrudeGeometry(s, { depth: 0.16, bevelThickness: 0.14, bevelSize: 0.1, bevelOffset: -0.08, bevelSegments: 6, curveSegments: 24 });
  g.translate(0, 0, -0.08);
  return g;
}

/** The pixel sunglasses, W being the glints. */
const GLASSES = [
  '####################',
  '#W#W######W#W####',
  '##W#W######W#W###',
  '.##W####.###W###',
  '..#####...#####',
];
const PX = 23.15;

function glasses(ink: THREE.Material, glint: THREE.Material) {
  const cells: [boolean, THREE.Vector3][] = [];
  GLASSES.forEach((row, r) =>
    [...row].forEach((ch, c) => {
      if (ch === '.') return;
      const [x, y] = [64 + (c + 0.5) * PX, 489 + (r + 0.5) * 22];
      const z = side(Math.max(150, x), 540) + 0.05;
      const p = P(x, y);
      for (const way of [1, -1]) cells.push([ch === 'W', new THREE.Vector3(p.x, p.y, z * way)]);
    }),
  );
  const g = new THREE.Group();
  const box = new THREE.BoxGeometry(PX / 100 + 0.004, 0.222, 0.3);
  for (const white of [false, true]) {
    const mine = cells.filter(([w]) => w === white);
    const m = new THREE.InstancedMesh(box, white ? glint : ink, mine.length);
    mine.forEach(([, v], i) => m.setMatrixAt(i, new THREE.Matrix4().makeTranslation(v)));
    m.castShadow = !white;
    g.add(m);
  }
  // the bar that joins both sides in front of the nose
  const bar = new THREE.Mesh(new THREE.BoxGeometry(PX / 100, 0.44, 2 * side(150, 540) + 0.2), ink);
  const p = P(64 + PX / 2, 511);
  bar.position.set(p.x, p.y, 0);
  g.add(bar);
  return g;
}

function smile(ink: THREE.Material) {
  const g = new THREE.Group();
  for (const way of [1, -1]) {
    const pts = [[229, 652], [250, 666], [282, 672], [312, 660], [333, 637]].map(([x, y]) => {
      const p = P(x!, y!);
      return new THREE.Vector3(p.x, p.y, side(x!, y!) * way);
    });
    const tube = new THREE.TubeGeometry(new THREE.CatmullRomCurve3(pts), 40, 0.075, 12);
    g.add(new THREE.Mesh(tube, ink));
    for (const end of [pts[0]!, pts[4]!]) {
      const cap = new THREE.Mesh(new THREE.SphereGeometry(0.075, 12, 12), ink);
      cap.position.copy(end);
      g.add(cap);
    }
  }
  return g;
}

export type Whale = ReturnType<typeof makeWhale>;

export function makeWhale() {
  const skin = new THREE.MeshPhysicalMaterial({ color: '#f4f4f0', vertexColors: true, roughness: 0.42, clearcoat: 0.35, clearcoatRoughness: 0.4 });
  const ink = new THREE.MeshStandardMaterial({ color: '#0b0b0c', roughness: 0.35 });
  const glint = new THREE.MeshStandardMaterial({ color: '#fff', emissive: '#fff', emissiveIntensity: 0.25, roughness: 0.4 });

  const body = new THREE.Mesh(bodyGeometry(), skin);
  body.castShadow = body.receiveShadow = true;
  const tail = new THREE.Group();
  tail.position.set(ROOT.x, ROOT.y, 0);
  const plain = skin.clone();
  plain.vertexColors = false;
  const flukes = new THREE.Mesh(tailGeometry(), plain);
  flukes.castShadow = true;
  tail.add(flukes);
  const shades = glasses(ink, glint);
  const group = new THREE.Group();
  group.add(body, tail, shades, smile(ink));
  return { group, tail, shades };
}

/** Where cargo sits on its back: three as in the logo, more get smaller and pile up. */
export function berths(n: number) {
  const deck = (x: number) => 1.72 - 0.045 * (x + 3.7) - 0.02 * Math.max(0, x - 1) ** 2;
  if (n <= 3) {
    return [
      { x: -1.55, y: deck(-1.55) + 0.73, z: 0, s: 1 },
      { x: 0.98, y: deck(0.98) + 0.73, z: 0, s: 1 },
      { x: -0.25, y: deck(-0.25) + 2.27, z: 0, s: 1 },
    ].slice(0, n);
  }
  const s = 0.62;
  const rows = [4, 3, 2, 1];
  const all = rows.flatMap((count, r) =>
    Array.from({ length: count }, (_, i) => {
      const x = -0.35 + (i - (count - 1) / 2) * 2.4 * s;
      return { x, y: deck(x) + (0.74 + r * 1.52) * s, z: 0, s };
    }),
  );
  return all.slice(0, n);
}
