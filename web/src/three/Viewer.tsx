import { useEffect, useRef, useState } from 'react';
import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import s from './Viewer.module.css';
import { addLights, dispose, frame, loadModel, orient } from './model';
import { readToken } from '../theme/ThemeProvider';
import { useI18n } from '../i18n';
import { useTheme } from '../theme/ThemeProvider';

/** Interactive STL/3MF viewer (rotate, zoom, pan). Colors come from the theme tokens. */
export function Viewer({ fileId, fileType }: { fileId: number; fileType: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<'loading' | 'ready' | 'error'>('loading');
  const { t } = useI18n();
  const { active } = useTheme();

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let disposed = false;
    const renderer = new THREE.WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    scene.background = new THREE.Color(readToken('color-viewer-bg') || '#222');
    addLights(scene);
    const camera = new THREE.PerspectiveCamera(35, 1, 0.1, 1000);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    let obj: THREE.Object3D | null = null;
    let raf = 0;

    const draw = () => {
      raf = 0;
      if (controls.update()) schedule();
      renderer.render(scene, camera);
    };
    const schedule = () => {
      if (!raf) raf = requestAnimationFrame(draw);
    };
    controls.addEventListener('change', schedule);

    const resize = () => {
      const w = el.clientWidth;
      const h = el.clientHeight;
      renderer.setSize(w, h, false);
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
      schedule();
    };
    const ro = new ResizeObserver(resize);
    ro.observe(el);

    loadModel(fileId, fileType)
      .then((o) => {
        if (disposed) return dispose(o);
        obj = o;
        scene.add(o);
        const box = orient(o);
        const size = box.getSize(new THREE.Vector3());
        const extent = Math.max(size.x, size.z) * 1.6;
        const step = 10 ** Math.floor(Math.log10(Math.max(extent / 10, 0.1)));
        const grid = new THREE.GridHelper(
          Math.ceil(extent / step) * step,
          Math.ceil(extent / step),
          new THREE.Color(readToken('color-viewer-grid') || '#444'),
          new THREE.Color(readToken('color-viewer-grid') || '#444'),
        );
        scene.add(grid);
        frame(camera, box, controls.target);
        controls.update();
        setState('ready');
        resize();
      })
      .catch(() => !disposed && setState('error'));

    return () => {
      disposed = true;
      if (raf) cancelAnimationFrame(raf);
      ro.disconnect();
      controls.dispose();
      if (obj) dispose(obj);
      renderer.dispose();
      renderer.domElement.remove();
    };
    // Re-create when the theme changes so colors follow the tokens.
  }, [fileId, fileType, active]);

  return (
    <div className={s.viewer} ref={ref}>
      {state !== 'ready' && (
        <div className={s.status}>
          {state === 'loading' ? t('common.loading') : t('detail.noPreview')}
        </div>
      )}
    </div>
  );
}
