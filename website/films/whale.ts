/** Writes the page's own whale and crate as plain meshes, for shots.py to load into Blender (y up there becomes z up). */
import { writeFileSync } from 'node:fs';
import * as THREE from 'three';
import { makeWhale } from '../src/features/launch/scene/whale';
import { slotsGeometry } from '../src/features/launch/scene/crates';

type Mesh = { v: number[]; f: number[]; c?: number[] };
const add = (into: Mesh, g: THREE.BufferGeometry, m: THREE.Matrix4) => {
  const [p, c, base] = [g.attributes.position!, g.attributes.color, into.v.length / 3];
  const q = new THREE.Vector3();
  for (let i = 0; i < p.count; i++) {
    q.fromBufferAttribute(p as THREE.BufferAttribute, i).applyMatrix4(m);
    into.v.push(...[q.x, -q.z, q.y].map((n) => +n.toFixed(4)));
    if (c) (into.c ??= []).push(+c.getX(i).toFixed(3));
  }
  const ix = g.index ? [...g.index.array] : [...Array(p.count).keys()];
  into.f.push(...ix.map((i) => i + base));
};
const from = (o: THREE.Object3D, inkOnly?: boolean) => {
  const out: Mesh = { v: [], f: [] };
  o.updateMatrixWorld(true);
  const back = o.matrixWorld.clone().invert();
  o.traverse((x) => {
    if (!(x instanceof THREE.Mesh)) return;
    const white = (x.material as THREE.MeshStandardMaterial).emissiveIntensity === 0.25;
    if (inkOnly !== undefined && white === inkOnly) return;
    const m = back.clone().multiply(x.matrixWorld);
    if (x instanceof THREE.InstancedMesh)
      for (let i = 0; i < x.count; i++) {
        const k = new THREE.Matrix4();
        x.getMatrixAt(i, k);
        add(out, x.geometry, m.clone().multiply(k));
      }
    else add(out, x.geometry, m);
  });
  return out;
};

const w = makeWhale();
const [body, , , smile] = w.group.children;
const slots: Mesh = { v: [], f: [] };
add(slots, slotsGeometry(), new THREE.Matrix4());
writeFileSync(
  'whale.json',
  JSON.stringify({ body: from(body!), tail: from(w.tail), root: [w.tail.position.x, w.tail.position.y], ink: from(w.shades, true), glint: from(w.shades, false), smile: from(smile!), slots }),
);
