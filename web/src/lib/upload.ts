// Multipart upload with progress (fetch has no upload progress, hence XHR).

function csrf(): string {
  const m = /(?:^|;\s*)kramuri_csrf=([^;]+)/.exec(document.cookie);
  return m ? decodeURIComponent(m[1]) : '';
}

export function uploadFiles(opts: {
  files: File[];
  designId?: number;
  name?: string;
  /** First uploaded image becomes the design's cover (photo of the finished piece). */
  asCover?: boolean;
  onProgress?: (fraction: number) => void;
}): Promise<{ design_ids: number[] }> {
  const form = new FormData();
  if (opts.designId) form.append('design_id', String(opts.designId));
  if (opts.name) form.append('name', opts.name);
  if (opts.asCover) form.append('as_cover', 'true');
  opts.files.forEach((f) => form.append('files', f, f.name));
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/api/upload');
    xhr.setRequestHeader('X-CSRF-Token', csrf());
    xhr.upload.onprogress = (e) => e.lengthComputable && opts.onProgress?.(e.loaded / e.total);
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve(JSON.parse(xhr.responseText));
      } else {
        let msg = xhr.statusText || String(xhr.status);
        try {
          msg = JSON.parse(xhr.responseText).message ?? msg;
        } catch {
          // not JSON
        }
        reject(new Error(msg));
      }
    };
    xhr.onerror = () => reject(new Error('network error'));
    xhr.send(form);
  });
}

export const IMAGE_ACCEPT = 'image/png,image/jpeg,image/webp';

export function isImage(f: File): boolean {
  return (
    /\.(png|jpe?g|webp)$/i.test(f.name) ||
    ['image/png', 'image/jpeg', 'image/webp'].includes(f.type)
  );
}
