// Offscreen rendering of STL/3MF previews in the browser. The PNG is uploaded to the
// server, which validates and re-encodes it — so the server needs no 3D renderer.

import { request } from '../api/client';

const queued = new Set<number>();
const failed = new Set<number>();
let chain: Promise<void> = Promise.resolve();

/** Queues a client-side preview; calls `onDone` after a successful upload. */
export function requestThumbnail(fileId: number, fileType: string, onDone: () => void) {
  if (queued.has(fileId) || failed.has(fileId)) return;
  queued.add(fileId);
  chain = chain.then(async () => {
    try {
      // three.js is loaded only when a 3D preview is actually needed.
      const { renderThumbnail } = await import('./render');
      const png = await renderThumbnail(fileId, fileType);
      await request('POST', `/files/${fileId}/client-preview`, undefined, {
        raw: png,
        contentType: 'image/png',
      });
      onDone();
    } catch (e) {
      failed.add(fileId);
      console.warn(`client preview for file ${fileId} failed`, e);
    } finally {
      queued.delete(fileId);
    }
  });
}
