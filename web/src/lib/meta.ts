// Category-specific metadata rows for the detail page.

import type { FileInfo } from '../api/types';
import type { TKey } from '../i18n';

type T = (k: TKey, p?: Record<string, string | number>) => string;
type Num = (n: number, digits?: number) => string;

function str(v: unknown): string | null {
  if (typeof v === 'string' && v.trim()) return v.trim();
  if (typeof v === 'number') return String(v);
  return null;
}

function list(v: unknown): string | null {
  return Array.isArray(v) && v.length
    ? v.filter((x) => typeof x === 'string' && x).join(', ') || null
    : null;
}

function duration(sec: number): string {
  const h = Math.floor(sec / 3600);
  const m = Math.round((sec % 3600) / 60);
  return h ? `${h} h ${m} min` : `${m} min`;
}

export function metaRows(f: FileInfo, t: T, num: Num): [string, string][] {
  const m = f.metadata ?? {};
  const rows: [string, string | null][] = [];
  switch (f.file_type) {
    case 'svg': {
      const w = str(m.width);
      const h = str(m.height);
      rows.push([t('meta.dimensions'), w && h ? `${w} × ${h}` : str(m.view_box)]);
      rows.push([t('meta.title'), str(m.title)]);
      rows.push([t('meta.texts'), list(m.texts)]);
      break;
    }
    case 'png':
    case 'jpeg':
    case 'webp':
      rows.push([t('meta.pixels'), m.width_px ? `${m.width_px} × ${m.height_px}` : null]);
      break;
    case 'stl': {
      const s = m.size as { x: number; y: number; z: number } | undefined;
      rows.push([
        t('meta.dimensions'),
        s ? `${num(s.x, 2)} × ${num(s.y, 2)} × ${num(s.z, 2)} mm` : null,
      ]);
      rows.push([t('meta.triangles'), typeof m.triangles === 'number' ? num(m.triangles) : null]);
      rows.push([t('meta.title'), str(m.name)]);
      break;
    }
    case '3mf': {
      const md = (m.metadata ?? {}) as Record<string, unknown>;
      rows.push([t('meta.title'), str(md.Title)]);
      rows.push([t('meta.designer'), str(md.Designer)]);
      rows.push([t('meta.license'), str(md.License) ?? str(md.LicenseTerms) ?? str(md.Copyright)]);
      rows.push([t('meta.comment'), str(md.Description)]);
      rows.push([t('meta.system'), str(md.Application)]);
      break;
    }
    case 'gcode': {
      const slicer = [str(m.slicer), str(m.slicer_version)].filter(Boolean).join(' ');
      rows.push([t('meta.slicer'), slicer || null]);
      rows.push([
        t('meta.printTime'),
        typeof m.print_time_s === 'number' ? duration(m.print_time_s) : null,
      ]);
      const fil = [
        typeof m.filament_g === 'number' ? `${num(m.filament_g, 1)} g` : null,
        typeof m.filament_mm === 'number' ? `${num(m.filament_mm / 1000, 2)} m` : null,
        str(m.filament_type),
      ].filter(Boolean);
      rows.push([t('meta.filament'), fil.length ? fil.join(', ') : null]);
      rows.push([
        t('meta.layerHeight'),
        typeof m.layer_height_mm === 'number' ? `${num(m.layer_height_mm, 2)} mm` : null,
      ]);
      rows.push([t('meta.printer'), str(m.printer_model)]);
      rows.push([
        t('meta.nozzle'),
        typeof m.nozzle_diameter_mm === 'number' ? `${num(m.nozzle_diameter_mm, 2)} mm` : null,
      ]);
      break;
    }
    case 'fcstd': {
      const p = (m.properties ?? {}) as Record<string, unknown>;
      rows.push([t('meta.title'), str(p.Label)]);
      rows.push([t('meta.comment'), str(p.Comment)]);
      rows.push([t('meta.author'), str(p.CreatedBy)]);
      rows.push([t('meta.organization'), str(p.Company)]);
      rows.push([t('meta.license'), str(p.License)]);
      rows.push([t('meta.program'), str(m.program_version)]);
      break;
    }
    case 'lbrn2':
    case 'lbrn': {
      const layers =
        (m.layers as { name?: string; speed?: number; max_power?: number }[] | undefined) ?? [];
      rows.push([
        t('meta.system'),
        [str(m.app_version) && `LightBurn ${m.app_version}`, str(m.device)]
          .filter(Boolean)
          .join(', ') || null,
      ]);
      rows.push([
        t('meta.layers'),
        layers.length
          ? layers
              .map((l) => {
                const detail = [
                  typeof l.speed === 'number' ? `${t('meta.speed')} ${num(l.speed)}` : null,
                  typeof l.max_power === 'number' ? `${num(l.max_power)} %` : null,
                ].filter(Boolean);
                return `${l.name ?? '?'}${detail.length ? ` (${detail.join(', ')})` : ''}`;
              })
              .join('; ')
          : null,
      ]);
      rows.push([t('meta.notes'), str(m.notes)]);
      break;
    }
    case 'dxf': {
      const s = m.size as { x: number; y: number } | undefined;
      const unit = str(m.units) ?? '';
      rows.push([
        t('meta.dimensions'),
        s ? `${num(s.x, 2)} × ${num(s.y, 2)} ${unit}`.trim() : null,
      ]);
      rows.push([t('meta.layers'), list(m.layers)]);
      rows.push([t('meta.texts'), list(m.texts)]);
      break;
    }
    case 'step':
      rows.push([t('meta.title'), list(m.description) ?? str(m.name)]);
      rows.push([t('meta.author'), list(m.authors)]);
      rows.push([t('meta.organization'), list(m.organizations)]);
      rows.push([t('meta.system'), str(m.originating_system) ?? str(m.preprocessor)]);
      break;
  }
  return rows.filter((r): r is [string, string] => r[1] !== null);
}
