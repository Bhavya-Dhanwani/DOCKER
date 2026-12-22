import * as THREE from 'three';

/** A sea of dots, rolling, with rings running out from wherever it was touched. */
export function makeSea(ink = '#f1f1ee', lime = '#d4ff3f') {
  const [NX, NZ] = [230, 110];
  const [W, D] = [64, 46];
  const pos = new Float32Array(NX * NZ * 3);
  for (let i = 0, k = 0; k < NZ; k++) {
    for (let j = 0; j < NX; j++, i += 3) {
      pos[i] = (j / (NX - 1) - 0.5) * W + ((k % 2) * W) / NX / 2;
      pos[i + 2] = 12 - (k / (NZ - 1)) ** 1.25 * D;
    }
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.BufferAttribute(pos, 3));
  const uniforms = {
    t: { value: 0 },
    size: { value: 1 },
    ink: { value: new THREE.Color(ink) },
    lime: { value: new THREE.Color(lime) },
    at: { value: new THREE.Vector3(0, 0, 99) }, // x, z of the cursor on the water
    hit: { value: new THREE.Vector3(0, 0, -99) }, // x, z and time of the last splash
  };
  const material = new THREE.ShaderMaterial({
    uniforms,
    transparent: true,
    depthWrite: false,
    vertexShader: /* glsl */ `
      uniform float t, size; uniform vec3 at, hit;
      varying float vLime, vFade;
      void main() {
        vec3 p = position;
        float a = sin(p.x * .42 + t * .9) * .22 + sin(p.z * .7 - t * 1.1 + p.x * .18) * .2 + sin((p.x - p.z) * .95 + t * .7) * .08;
        float near = exp(-dot(p.xz - at.xy, p.xz - at.xy) * .16);
        float r = distance(p.xz, hit.xy), s = t - hit.z;
        float ring = exp(-pow(r - s * 7., 2.) * .5) * exp(-s * 1.1) * step(0., s);
        p.y += a - near * .55 + ring * 1.5;
        vLime = clamp(near * 1.2 + ring * 1.6, 0., 1.);
        vec4 mv = modelViewMatrix * vec4(p, 1.);
        gl_Position = projectionMatrix * mv;
        vFade = smoothstep(56., 26., -mv.z) * smoothstep(15., 23., -mv.z) * (.45 + a * 1.1);
        gl_PointSize = size * (1. + vLime * .9 + a * .8) * 46. / -mv.z;
      }`,
    fragmentShader: /* glsl */ `
      uniform vec3 ink, lime; varying float vLime, vFade;
      void main() {
        float d = length(gl_PointCoord - .5);
        if (d > .5) discard;
        gl_FragColor = vec4(mix(ink, lime, vLime), max(vFade, vLime * .9) * smoothstep(.5, .38, d));
        #include <colorspace_fragment>
      }`,
  });
  const points = new THREE.Points(geometry, material);
  points.frustumCulled = false;
  return { points, uniforms };
}
