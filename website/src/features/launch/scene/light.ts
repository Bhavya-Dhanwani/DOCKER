import * as THREE from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

/** The renderer, lights and lens the page and the films share. */
export function studio(canvas: HTMLCanvasElement, alpha = true) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha, antialias: true, powerPreference: 'high-performance' });
  renderer.shadowMap.enabled = true;
  renderer.toneMapping = THREE.NeutralToneMapping;
  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environmentIntensity = 0.38;
  pmrem.dispose();
  const key = new THREE.DirectionalLight('#fff', 2.6);
  key.position.set(-7, 13, 11);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  Object.assign(key.shadow.camera, { left: -13, right: 13, top: 11, bottom: -11, near: 1, far: 44 });
  key.shadow.radius = 2.5;
  key.shadow.normalBias = 0.04;
  const rim = new THREE.DirectionalLight('#d4ff3f', 1.5);
  rim.position.set(9, 3, -8);
  scene.add(key, rim);
  const camera = new THREE.PerspectiveCamera(28, 1, 1, 90);
  camera.position.z = 26;
  /** How much of the world the camera sees at z = 0. */
  const view = { w: 1, h: 2 * 26 * Math.tan((14 * Math.PI) / 180) };
  const size = (w: number, h: number, ratio: number) => {
    renderer.setPixelRatio(ratio);
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    view.w = view.h * camera.aspect;
  };
  return { renderer, scene, camera, view, size };
}
