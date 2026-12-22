import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

export const CRATE = { w: 2.3, h: 1.5, d: 1.7 };
export type Berth = { x: number; y: number; z: number; s: number; /** how much of its height is left */ sy?: number };

/** The logo's three slots, on every side of the crate. */
export function slotsGeometry() {
  const { w, h, d } = CRATE;
  const parts: THREE.BufferGeometry[] = [];
  for (const way of [1, -1]) {
    for (const i of [-1, 0, 1]) parts.push(new RoundedBoxGeometry(0.23, h * 0.63, 0.06, 2, 0.03).translate(i * 0.56, 0, (way * d) / 2));
    for (const i of [-1, 0, 1]) parts.push(new RoundedBoxGeometry(0.06, h * 0.63, 0.2, 2, 0.03).translate((way * w) / 2, 0, i * 0.42));
  }
  return mergeGeometries(parts);
}

type Item = { on: boolean; live: boolean; wait: number; y: number; v: number; x: number; z: number; s: number; sy: number; to: Berth; lean: number };

const M = new THREE.Matrix4();
const Q = new THREE.Quaternion();
const E3 = new THREE.Euler();
const V = new THREE.Vector3();
const S = new THREE.Vector3();

/** A load of crates that drop onto their places with a bounce, and are lifted off again. */
export class Crates {
  group = new THREE.Group();
  private box: THREE.InstancedMesh;
  private slots: THREE.InstancedMesh;
  private items: Item[];

  constructor(private max: number, color: THREE.ColorRepresentation, private sky = 14) {
    const { w, h, d } = CRATE;
    this.box = new THREE.InstancedMesh(new RoundedBoxGeometry(w, h, d, 3, 0.09), new THREE.MeshStandardMaterial({ color, roughness: 0.5 }), max);
    this.slots = new THREE.InstancedMesh(slotsGeometry(), new THREE.MeshStandardMaterial({ color: '#0b0b0c', roughness: 0.6 }), max);
    this.box.castShadow = this.box.receiveShadow = true;
    this.box.frustumCulled = this.slots.frustumCulled = false; // they move, their bounds do not
    this.group.add(this.box, this.slots);
    this.items = Array.from({ length: max }, () => ({ on: false, live: false, wait: 0, y: 0, v: 0, x: 0, z: 0, s: 1, sy: 1, to: { x: 0, y: 0, z: 0, s: 1 }, lean: 0 }));
    for (let i = 0; i < max; i++) this.put(i, 0, 0, 0, 0);
  }

  paint(i: number, color: THREE.ColorRepresentation) {
    this.box.setColorAt(i, new THREE.Color(color));
    this.box.instanceColor!.needsUpdate = true;
  }

  /** Puts crate i somewhere by hand; s = 0 hides it. */
  put(i: number, x: number, y: number, z: number, s: number, sy = 1, rx = 0, ry = 0, rz = 0) {
    // what is cut off a crate goes from its top: it keeps standing on its floor
    M.compose(V.set(x, y - (CRATE.h * s * (1 - sy)) / 2, z), Q.setFromEuler(E3.set(rx, ry, rz)), S.set(s, s * sy, s));
    this.box.setMatrixAt(i, M);
    this.slots.setMatrixAt(i, M);
    this.box.instanceMatrix.needsUpdate = this.slots.instanceMatrix.needsUpdate = true;
  }

  /** The places to fill. Those already filled slide over; the rest drop in, or go up and away. */
  set(berths: Berth[], still = false) {
    let queue = 0;
    this.items.forEach((it, i) => {
      const to = berths[i];
      if (!to) {
        if (it.on) {
          it.wait = 0.012 * (berths.length + this.max - i);
          it.v = 0;
        }
        it.on = false;
        if (still) it.live = false;
        return;
      }
      if (!it.on) {
        Object.assign(it, { x: to.x, z: to.z, s: to.s, sy: to.sy ?? 1, y: to.y + (still ? 0 : this.sky), v: 0, wait: still ? 0 : queue++ * 0.032, lean: (Math.random() - 0.5) * 0.5 });
      }
      it.on = it.live = true;
      it.to = to;
    });
  }

  /** Everything jumps. */
  hop(power = 7) {
    for (const it of this.items) if (it.on && it.y - it.to.y < 0.05) it.v = power * (0.5 + Math.random() * 0.7);
  }

  tick(dt: number) {
    this.box.count = this.slots.count = this.items.findLastIndex((it) => it.live || it.on) + 1; // the rest are not drawn at all
    const ease = 1 - Math.exp(-10 * dt);
    this.items.forEach((it, i) => {
      if (!it.live) return this.put(i, 0, 0, 0, 0);
      if (it.wait > 0) it.wait -= dt;
      else if (it.on) {
        it.v -= 46 * dt;
        it.y += it.v * dt;
        if (it.y <= it.to.y) {
          it.y = it.to.y;
          it.v = it.v < -2.5 ? -it.v * 0.28 : 0;
        }
      } else {
        it.v += 60 * dt;
        it.y += it.v * dt;
        if (it.y > it.to.y + this.sky) it.live = false;
      }
      it.x += (it.to.x - it.x) * ease;
      it.z += (it.to.z - it.z) * ease;
      it.s += (it.to.s - it.s) * ease;
      it.sy += ((it.to.sy ?? 1) - it.sy) * ease;
      const up = Math.min(1, Math.max(0, it.y - it.to.y) / 3);
      this.put(i, it.x, it.y, it.z, it.s, it.sy, up * it.lean, 0, up * it.lean);
    });
  }
}

/** A tidy pile standing on y = 0: `count` crates, the last one cut to the fraction left over. */
export function pile(count: number, s: number, wide = 5, deep = 2): Berth[] {
  return Array.from({ length: Math.ceil(count) }, (_, i) => {
    const layer = Math.floor(i / (wide * deep));
    const n = i % (wide * deep);
    const col = Math.floor(n / deep); // from the middle outwards
    const x = (col % 2 ? 1 : -1) * Math.ceil(col / 2);
    return {
      x: x * CRATE.w * s * 1.03,
      y: (layer + 0.5) * CRATE.h * s * 1.01,
      z: (0.5 - (n % deep)) * CRATE.d * s * 1.03,
      s,
      sy: Math.min(1, count - i),
    };
  });
}
