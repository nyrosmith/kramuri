import * as THREE from 'three';
import { addLights, dispose, frame, loadModel, orient } from './model';

const SIZE = 512;
let renderer: THREE.WebGLRenderer | null = null;

function getRenderer(): THREE.WebGLRenderer {
  if (!renderer) {
    renderer = new THREE.WebGLRenderer({
      antialias: true,
      alpha: true,
      preserveDrawingBuffer: true,
    });
    renderer.setPixelRatio(1);
    renderer.setSize(SIZE, SIZE, false);
    renderer.setClearColor(0x000000, 0);
  }
  return renderer;
}

export async function renderThumbnail(fileId: number, fileType: string): Promise<Blob> {
  const obj = await loadModel(fileId, fileType);
  try {
    const scene = new THREE.Scene();
    addLights(scene);
    scene.add(obj);
    const box = orient(obj);
    const camera = new THREE.PerspectiveCamera(30, 1, 0.1, 1000);
    frame(camera, box, new THREE.Vector3());
    const r = getRenderer();
    r.render(scene, camera);
    return await new Promise<Blob>((resolve, reject) =>
      r.domElement.toBlob(
        (b) => (b ? resolve(b) : reject(new Error('toBlob failed'))),
        'image/png',
      ),
    );
  } finally {
    dispose(obj);
  }
}
