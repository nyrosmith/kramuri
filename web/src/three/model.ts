import * as THREE from 'three';
import { STLLoader } from 'three/examples/jsm/loaders/STLLoader.js';
import { ThreeMFLoader } from 'three/examples/jsm/loaders/3MFLoader.js';
import { readToken } from '../theme/ThemeProvider';

export async function loadModel(fileId: number, fileType: string): Promise<THREE.Object3D> {
  const resp = await fetch(`/api/files/${fileId}/download`, { credentials: 'same-origin' });
  if (!resp.ok) throw new Error(`download failed: ${resp.status}`);
  const buf = await resp.arrayBuffer();
  const material = new THREE.MeshStandardMaterial({
    color: new THREE.Color(readToken('color-viewer-model') || 'orange'),
    roughness: 0.55,
    metalness: 0.05,
  });
  if (fileType === 'stl') {
    const geometry = new STLLoader().parse(buf);
    geometry.computeVertexNormals();
    return new THREE.Mesh(geometry, material);
  }
  const group = new ThreeMFLoader().parse(buf);
  // One consistent look for all models: the theme's model color.
  group.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      o.material = material;
      o.geometry.computeVertexNormals();
    }
  });
  return group;
}

/** 3D printing formats are Z-up; three.js is Y-up. */
export function orient(obj: THREE.Object3D): THREE.Box3 {
  obj.rotation.x = -Math.PI / 2;
  obj.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(obj);
  const center = box.getCenter(new THREE.Vector3());
  obj.position.sub(new THREE.Vector3(center.x, box.min.y, center.z));
  obj.updateMatrixWorld(true);
  return new THREE.Box3().setFromObject(obj);
}

export function addLights(scene: THREE.Scene) {
  scene.add(new THREE.HemisphereLight(0xffffff, 0x444444, 1.6));
  const key = new THREE.DirectionalLight(0xffffff, 1.8);
  key.position.set(1, 2, 1.5);
  scene.add(key);
  const rim = new THREE.DirectionalLight(0xffffff, 0.6);
  rim.position.set(-1.5, 0.5, -1);
  scene.add(rim);
}

/** Places the camera so the whole box is visible from an isometric-ish angle. */
export function frame(camera: THREE.PerspectiveCamera, box: THREE.Box3, target: THREE.Vector3) {
  const sphere = box.getBoundingSphere(new THREE.Sphere());
  const radius = Math.max(sphere.radius, 0.001);
  const dist = radius / Math.sin((camera.fov * Math.PI) / 360);
  target.copy(sphere.center);
  camera.position
    .copy(sphere.center)
    .add(new THREE.Vector3(1, 0.8, 1.2).normalize().multiplyScalar(dist * 1.05));
  camera.near = dist / 100;
  camera.far = dist * 100;
  camera.updateProjectionMatrix();
  camera.lookAt(target);
}

export function dispose(obj: THREE.Object3D) {
  obj.traverse((o) => {
    if (o instanceof THREE.Mesh) {
      o.geometry.dispose();
      const m = o.material as THREE.Material | THREE.Material[];
      (Array.isArray(m) ? m : [m]).forEach((x) => x.dispose());
    }
  });
}
