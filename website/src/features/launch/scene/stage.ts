import * as THREE from 'three';
import { Crates, pile, type Berth } from './crates';
import { studio } from './light';
import { makeSea } from './sea';
import { berths, makeWhale } from './whale';

const clamp = (x: number, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const mix = THREE.MathUtils.lerp;
const SKY = 11; // where the glasses fall from, in the whale's own units

/** A four-pointed flash. */
function sparkle() {
  const s = new THREE.Shape();
  for (let i = 0; i < 8; i++) {
    const [r, a] = [i % 2 ? 0.13 : 1, (i * Math.PI) / 4];
    s[i ? 'lineTo' : 'moveTo'](Math.cos(a) * r, Math.sin(a) * r);
  }
  return new THREE.ShapeGeometry(s);
}

/**
 * The page's one 3D scene, on a canvas fixed behind the words. Each section that uses it is found by
 * its id; where that section is on screen decides what is shown and where, so the scene scrolls with
 * the page:
 *   #top      the whale, putting its glasses on; it dives as the page scrolls on
 *   #weight   two piles of crates, 100 MB each
 *   #try      the whale again, carrying whatever the terminal runs
 *   #install  back on the sea
 */
export class Stage {
  private s: ReturnType<typeof studio>;
  private whale = makeWhale();
  private cargo = new Crates(10, '#f4f4f0');
  private theirs = new Crates(40, '#4a4a50');
  private ours = new Crates(10, '#d4ff3f');
  private sea = makeSea();
  private last = 0;
  private raf = 0;
  private off = new AbortController();
  private mouse = { x: 0, y: 0, in: false };
  private turn = { x: 0, y: 0 };
  private spin = { at: 0, v: 0, drag: 0 }; // the whale turned round by hand
  private leap = { y: 0, v: 0 };
  private scene = '';
  private load = 3; // crates on its back
  private shown = -1;
  private weights: [number, number] = [0, 0];
  private shades = { y: SKY, v: 0, on: false }; // how high the glasses are above its nose
  private dip = { y: 0, v: 0 }; // it gives when they land on it
  private shine = 9; // seconds since they settled
  private star = new THREE.Mesh(sparkle(), new THREE.MeshBasicMaterial({ color: '#fff', depthTest: false, toneMapped: false }));
  private narrow = false;
  private sharp = 1.5; // the most pixels drawn per CSS pixel; less on computers that cannot keep up
  private pace = 16; // how long a frame takes, in ms, smoothed
  private spots = ['top', 'weight', 'try', 'install'].map((id) => document.getElementById(id)!);
  private fit: () => void;
  onhover?: (over: boolean) => void;

  constructor(private canvas: HTMLCanvasElement, private still: boolean) {
    this.s = studio(canvas);
    const { scene } = this.s;
    this.whale.group.add(this.cargo.group);
    scene.add(this.whale.group, this.theirs.group, this.ours.group, this.sea.points);
    this.whale.group.rotation.order = 'YXZ';
    this.star.position.set(-3.1, 0.62, 2.1); // the corner of a lens
    this.star.renderOrder = 9;
    this.whale.shades.add(this.star);
    this.s.renderer.compile(scene, this.s.camera); // all of it now, behind the loader, not as it scrolls in
    const on = { signal: this.off.signal };
    const fit = (this.fit = () => {
      this.narrow = innerWidth < 760;
      this.s.size(innerWidth, innerHeight, Math.min(devicePixelRatio, this.sharp));
      this.sea.uniforms.size.value = Math.min(devicePixelRatio, this.sharp) * (innerHeight / 768);
      this.place();
      if (still) this.frame(0);
    });
    addEventListener('resize', fit, on);
    addEventListener('pointermove', (e) => this.move(e), { ...on, passive: true });
    addEventListener('pointerdown', (e) => this.down(e), on);
    const up = () => (this.spin.drag = 0);
    addEventListener('pointerup', up, on);
    addEventListener('pointercancel', up, on);
    document.documentElement.addEventListener('pointerleave', () => (this.mouse.in = false), on);
    // the whale moves off under a mouse that does not
    addEventListener('scroll', () => this.onhover?.(false), { ...on, passive: true });
    fit();
    if (still) addEventListener('scroll', () => this.frame(0), { ...on, passive: true });
    else this.raf = requestAnimationFrame(this.loop);
  }

  end() {
    cancelAnimationFrame(this.raf);
    this.off.abort();
    this.s.renderer.dispose();
  }

  /** The loader has gone: deal with it. */
  wear() {
    this.shades.on = true;
    if (this.still) return;
    // queue up behind Lenis, which has just started: it scrolls, then this draws, in the same frame
    cancelAnimationFrame(this.raf);
    this.raf = requestAnimationFrame(this.loop);
  }

  /** How many containers are on its back in the terminal's section. */
  carry(n: number) {
    this.load = n;
    if (this.still) this.frame(0);
  }

  /** The two piles, in crates of 100 MB. */
  weigh(theirs: number, ours: number) {
    this.weights = [theirs, ours];
    this.place();
    if (this.still) this.frame(0);
  }

  private place() {
    const [wide, deep] = this.narrow ? [3, 3] : [4, 2];
    const s = Math.min((this.s.view.w * (this.narrow ? 0.4 : 0.3)) / (wide * 2.37), (this.s.view.h * 0.5) / (5 * 1.52));
    const [a, b] = this.weights;
    this.theirs.set(pile(a, s, wide, deep), this.still);
    this.ours.set(pile(b, s, this.narrow ? 2 : 3, deep), this.still);
  }

  private world(e: { clientX: number; clientY: number }) {
    const { view } = this.s;
    return { x: (e.clientX / innerWidth - 0.5) * view.w, y: (0.5 - e.clientY / innerHeight) * view.h };
  }

  private overWhale(e: { clientX: number; clientY: number; target: EventTarget | null }) {
    if (!this.scene || this.scene === 'weight' || (e.target as Element).closest?.('a, button, input, [data-solid]')) return false;
    const p = this.world(e);
    const g = this.whale.group;
    return ((p.x - g.position.x) / (5 * g.scale.x)) ** 2 + ((p.y - g.position.y - 0.8 * g.scale.x) / (3.4 * g.scale.x)) ** 2 < 1;
  }

  private move(e: PointerEvent) {
    if (e.pointerType === 'mouse') {
      this.mouse = { x: e.clientX / innerWidth - 0.5, y: e.clientY / innerHeight - 0.5, in: true };
      this.onhover?.(this.overWhale(e));
    }
    if (this.spin.drag) {
      const d = e.clientX - this.spin.drag;
      this.spin.drag = e.clientX;
      this.spin.at += d * 0.011;
      this.spin.v = d * 0.5;
    }
  }

  private down(e: PointerEvent) {
    if (this.still) return;
    const p = this.world(e);
    if (this.sea.points.visible) this.sea.uniforms.hit.value.set(p.x * 1.1, -2, this.sea.uniforms.t.value);
    if (this.scene === 'weight' && !(e.target as Element).closest('a, button')) (p.x < 0 ? this.theirs : this.ours).hop(9);
    if (!this.overWhale(e)) return;
    if (e.pointerType === 'mouse') this.spin.drag = e.clientX;
    this.cargo.hop(8);
    this.leap.v = 7;
    if (this.shades.on && this.shades.y < 0.1) this.shades.v = 9; // knocked off, to land again
  }

  private loop = (now: number) => {
    const took = now - this.last;
    const dt = Math.min(0.033, took / 1000 || 0.016);
    this.last = now;
    this.frame(dt);
    if (this.scene && this.shades.on && took < 200) this.pace += (took - this.pace) * 0.03;
    if (this.pace > 20.5 && this.sharp > 1) {
      this.sharp = Math.max(1, this.sharp - 0.25);
      this.pace = 16;
      this.fit();
    }
    this.raf = requestAnimationFrame(this.loop);
  };

  /** Which section is on screen, how far it is pushed off it, in screens (up is positive), and how much of its pinned part has gone by. */
  private where() {
    for (const el of this.spots) {
      const id = el.id;
      const r = el.getBoundingClientRect();
      if (r.top >= innerHeight || r.bottom <= 0) continue;
      // where one gives way to another, the one with more of the screen wins
      const seen = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0);
      if (seen < innerHeight * 0.02) continue;
      const push = r.top > 0 ? -r.top / innerHeight : r.bottom < innerHeight ? 1 - r.bottom / innerHeight : 0;
      const far = r.height > innerHeight ? clamp(-r.top / (r.height - innerHeight)) : 0;
      return { id, push, far };
    }
    return { id: '', push: 0, far: 0 };
  }

  private frame(dt: number) {
    const { renderer, scene, camera, view } = this.s;
    const { id, push, far } = this.where();
    const fresh = id !== this.scene;
    this.scene = id;
    this.canvas.style.visibility = id ? '' : 'hidden';
    if (!id) return;

    const piles = id === 'weight';
    this.theirs.group.visible = this.ours.group.visible = piles;
    this.whale.group.visible = !piles;
    this.sea.points.visible = id === 'install';
    const t = (this.sea.uniforms.t.value += dt);
    const lift = push * view.h;

    if (piles) {
      const [side, floor] = [0.25, -0.36];
      this.theirs.group.position.set(-side * view.w, floor * view.h + lift, 0);
      this.ours.group.position.set(side * view.w, floor * view.h + lift, 0);
      const look = this.still ? 0 : this.mouse.x * 0.25;
      this.theirs.group.rotation.set(0.12, 0.32 + look, 0);
      this.ours.group.rotation.set(0.12, -0.32 + look, 0);
      this.theirs.tick(dt || 1);
      this.ours.tick(dt || 1);
    } else {
      this.swim(id, push, far, lift, dt, t, fresh);
    }

    if (this.sea.points.visible) {
      this.sea.points.position.y = view.h * (this.narrow ? mix(-0.6, -0.33, far) : -0.25) + lift;
      const at = this.sea.uniforms.at.value;
      if (this.mouse.in && this.mouse.y > 0) at.lerp(new THREE.Vector3(this.mouse.x * view.w * 1.15, 6 - (0.5 - this.mouse.y) * 26, 0), dt ? 0.12 : 1);
      else at.set(at.x, 99, 0);
    }
    renderer.render(scene, camera);
  }

  private swim(id: string, push: number, far: number, lift: number, dt: number, t: number, fresh: boolean) {
    const { view } = this.s;
    const g = this.whale.group;
    const n = id === 'try' ? this.load : 3;
    if (n !== this.shown || (fresh && id !== 'try' && n !== 3)) {
      this.cargo.set(berths(n), this.still || fresh);
      this.shown = n;
    }
    this.cargo.tick(dt || 1);

    // where it floats: x, y in screens, and how wide it is
    const pose = {
      top: this.narrow ? [0, -0.05, 0.84] : [0, -0.045, Math.min(0.43, (0.68 * view.h) / view.w)],
      try: this.narrow ? [0, 0.2, 0.62] : [0.25, -0.1, 0.36],
      install: this.narrow ? [0, mix(-0.5, -0.24, far), 0.6] : [0.3, -0.12, 0.36],
    }[id]!;
    // scrolling the first screen turns it all the way round and brings it closer
    const round = id === 'top' && !this.still ? far * far * (3 - 2 * far) : 0;
    const scale = ((pose[2]! * view.w) / 9.6) * (1 + round * 0.22);

    const dive = id === 'top' ? clamp(push) : 0;
    const calm = this.still ? 0 : 1;
    const bob = Math.sin(t * 1.3) * 0.12 * calm;
    this.leap.v -= 22 * dt;
    this.leap.y = Math.max(0, this.leap.y + this.leap.v * dt);
    if (!this.leap.y) this.leap.v = 0;
    g.position.set(pose[0]! * view.w - dive * 1.5, pose[1]! * view.h + lift - dive ** 2 * view.h * 1.9 + bob + this.leap.y + this.dip.y, 0);
    g.scale.set(scale * (1 - this.dip.y * 0.12), scale * (1 + this.dip.y * 0.22), scale * (1 - this.dip.y * 0.12));

    // it looks at the mouse, and can be turned round by hand
    const k = 1 - Math.exp(-5 * dt);
    this.turn.x = mix(this.turn.x, this.mouse.in ? this.mouse.x : 0, k);
    this.turn.y = mix(this.turn.y, this.mouse.in ? this.mouse.y : 0, k);
    if (!this.spin.drag) {
      this.spin.at += this.spin.v * dt;
      this.spin.v *= Math.exp(-2.2 * dt);
      const home = Math.round(this.spin.at / (Math.PI * 2)) * Math.PI * 2;
      if (Math.abs(this.spin.v) < 2) this.spin.at = mix(this.spin.at, home, 1 - Math.exp(-3 * dt));
    }
    g.rotation.set(0.1 + this.turn.y * 0.3, 0.3 + this.turn.x * 0.9 + this.spin.at + round * Math.PI * 2, Math.sin(t * 0.9) * 0.03 * calm + dive * 1.1 + this.leap.y * 0.05 - this.dip.y * 0.22);
    this.whale.tail.rotation.set(0, Math.sin(t * 2.2) * 0.22 * calm, Math.sin(t * 1.5) * 0.06 * calm);

    this.wearing(dt);
  }

  /** The glasses tumble out of the sky, hit its nose hard enough to push it down and rattle the crates, bounce, settle and flash. */
  private wearing(dt: number) {
    const { shades } = this.whale;
    const s = this.shades;
    if (this.still) s.y = 0;
    else if (s.on && (s.y > 0 || s.v)) {
      s.v -= 17 * dt;
      s.y += s.v * dt;
      if (s.y <= 0) {
        s.y = 0;
        const hit = Math.min(1, -s.v / 17);
        this.dip.v -= hit * 11;
        this.cargo.hop(hit * 9);
        s.v = hit > 0.12 ? -s.v * 0.3 : 0;
        if (!s.v) this.shine = 0;
      }
    }
    // a stiff spring; short steps keep it from blowing up on a slow frame
    for (let i = 0; i < 4; i++) {
      this.dip.v += (-190 * this.dip.y - 9 * this.dip.v) * (dt / 4);
      this.dip.y += this.dip.v * (dt / 4);
    }

    shades.visible = this.still || s.on;
    // they turn about their own middle, and are level again when they reach the nose
    const a = (s.y / SKY) ** 1.6 * Math.PI * 4; // hardly at all on a small bounce
    const [cx, cy] = [-2.2, 0.15];
    shades.rotation.z = a;
    shades.position.set(cx - cx * Math.cos(a) + cy * Math.sin(a), cy - cx * Math.sin(a) - cy * Math.cos(a) + s.y, 0);

    this.shine += dt;
    const f = clamp(this.shine / 0.8);
    this.star.visible = !this.still && f < 1;
    this.star.scale.setScalar(Math.sin(f * Math.PI) * 1.5);
    this.star.rotation.z = f * 1.6;
  }

}

export type { Berth };
