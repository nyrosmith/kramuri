export type MatchTier = 'exact' | 'partial' | 'fuzzy' | 'folder';
export type Sort = 'relevance' | 'name' | 'added' | 'modified' | 'manual';

export interface Query {
  text: string[];
  not_text: string[];
  categories: string[];
  not_categories: string[];
  tags: string[][];
  not_tags: string[];
  types: string[];
  not_types: string[];
  libraries: string[];
  not_libraries: string[];
  collections: string[];
  not_collections: string[];
  folders: string[];
  not_folders: string[];
  favorite: boolean | null;
  missing: boolean | null;
  duplicates: boolean | null;
  sort: Sort;
}

export interface DesignSummary {
  id: number;
  name: string;
  cover_file_id: number | null;
  icon_category: string;
  categories: string[];
  tags: string[];
  favorite: boolean;
  file_count: number;
  missing_count: number;
  has_duplicates: boolean;
  /** Present files whose content is also in another design. */
  duplicate_files: number;
  client_render: { file_id: number; file_type: string } | null;
  types: string[];
  created_at: number;
  updated_at: number;
  tier: MatchTier | null;
}

export interface FacetValue {
  value: string;
  count: number;
}

export interface Facets {
  categories: FacetValue[];
  tags: FacetValue[];
  types: FacetValue[];
  libraries: FacetValue[];
  collections: FacetValue[];
  folders: FacetValue[];
  all_categories: number;
  favorite: number;
  missing: number;
  duplicates: number;
}

export interface SearchResponse {
  query: Query;
  total: number;
  offset: number;
  items: DesignSummary[];
  facets: Facets;
  suggestion: string | null;
}

export interface Duplicate {
  file_id: number;
  design_id: number;
  design_name: string;
  library_name: string;
  rel_path: string;
}

export interface FileInfo {
  id: number;
  name: string;
  rel_path: string;
  /** Absolute location on the server. */
  path: string;
  library_id: number;
  library_name: string;
  library_kind: 'external' | 'managed';
  library_online: boolean;
  size: number;
  mtime: number;
  hash: string | null;
  file_type: string;
  type_label: string;
  category: string;
  metadata: Record<string, unknown>;
  status: 'present' | 'missing';
  missing_since: number | null;
  assignment: 'auto' | 'manual';
  error: string | null;
  preview_status: 'pending' | 'ready' | 'failed' | 'unsupported' | null;
  preview_reason: string | null;
  preview_origin: 'server' | 'client' | null;
  client_render: boolean;
  viewable_3d: boolean;
  downloadable: boolean;
  duplicates: Duplicate[];
  /** The user ignored these duplicates: listed, but not flagged. */
  duplicates_ignored: boolean;
  /** Unreadable file or failed preview. */
  problem: { kind: 'read' | 'preview'; reason: string; acknowledged: boolean } | null;
}

export interface DesignDetail {
  id: number;
  name: string;
  /** Name derived from the files; differs from `name` when a custom title is set. */
  default_name: string | null;
  description: string;
  source: string;
  license: string;
  manual_cover_file_id: number | null;
  cover_file_id: number | null;
  icon_category: string;
  categories: string[];
  favorite: boolean;
  tags: string[];
  auto_tags: string[];
  collections: { id: number; name: string }[];
  files: FileInfo[];
  /** Why these files form a design. */
  origin: DesignOrigin;
  created_at: number;
  updated_at: number;
}

export interface DesignOrigin {
  /** Automatic grouping (`tree` … `folder`), all files by hand, or uploaded. */
  kind: 'tree' | 'split' | 'stem' | 'folder' | 'manual' | 'managed';
  library_id: number | null;
  /** Folder of the rule's result ("" = library root). */
  folder: string;
  /** Shared file name (`stem`). */
  name: string | null;
  strategy: Grouping | null;
  /** Folder the strategy is set on; null = library default. */
  rule_folder: string | null;
  manual_files: number;
}

export interface Neighbour {
  id: number;
  name: string;
  cover_file_id: number | null;
  icon_category: string;
  file_count: number;
  updated_at: number;
  relation: 'same' | 'child' | 'parent' | 'sibling';
  /** The neighbour's folder ("" = library root). */
  folder: string;
  /** Name similar to the design's name. */
  similar: boolean;
}

export interface SplitPreview {
  by_name: { name: string; file_ids: number[] }[];
}

export interface FolderDiffGroup {
  name: string;
  design_id: number | null;
  files: number;
  sample: string[];
  changed: boolean;
}

export interface FolderDiff {
  before: FolderDiffGroup[];
  after: FolderDiffGroup[];
  before_total: number;
  after_total: number;
  changed_files: number;
  manual_files: number;
}

export interface Category {
  id: string;
  name_de: string;
  name_en: string;
  count: number;
}

export interface FileType {
  id: string;
  label: string;
  category: string;
  extensions: string[];
}

export interface Catalog {
  categories: Category[];
  types: FileType[];
  total: number;
  favorites: number;
  missing_files: number;
  /** Open duplicate entries (sets of designs sharing content). */
  duplicate_groups: number;
}

export interface Library {
  id: number;
  name: string;
  kind: 'external' | 'managed';
  root_path: string;
  grouping: Grouping;
  /** Removal requested, still running in the background. */
  removing: boolean;
  /** Folders with a grouping of their own. */
  folder_overrides: number;
  ignore_patterns: string[];
  folder_tags: boolean;
  folder_tag_ignores: string[];
  auto_tag_count: number;
  status: 'online' | 'offline';
  init_phase: 'registered' | 'inventory' | 'hashing' | 'processing' | 'ready';
  last_scan_at: number | null;
  last_error: string | null;
  created_at: number;
  stats: {
    files: number;
    present: number;
    missing: number;
    hashed: number;
    previews_done: number;
    previews_failed: number;
    previews_pending: number;
    file_errors: number;
    designs: number;
    /** Size of the present files. */
    bytes: number;
  };
  inventory: {
    running: boolean;
    done: number;
    total: number;
    /** Going through the folder, `found` files so far. */
    walking: boolean;
    found: number;
    queued: boolean;
  };
  /** Counts of the last scan. */
  last_scan: {
    new: number;
    changed: number;
    moved: number;
    missing: number;
    restored: number;
    expired: number;
    seconds: number;
  } | null;
  /** Queued behind the scan of this library. */
  waiting_for: string | null;
}

export interface StorageFolder {
  kind: 'previews' | 'uploads';
  path: string;
  default: string;
  is_default: boolean;
  /** Set in kramuri.toml or the environment: not changeable in the UI. */
  locked: boolean;
}

export interface Storage {
  data_dir: string;
  folders: StorageFolder[];
}

/** `whole` only as folder setting (manual correction). */
export type Grouping = 'auto' | 'stem' | 'folder' | 'tree' | 'whole';

export type GroupingWarning =
  | { kind: 'giant'; designs: number; files: number }
  | { kind: 'collection'; designs: number; files: number }
  | { kind: 'fragmented'; files: number };

export interface GroupingOption {
  strategy: Grouping;
  designs: number;
  single_file_designs: number;
  largest: { name: string; folder: string; files: number; sample: string[] }[];
  warnings: GroupingWarning[];
}

export interface GroupingPreview {
  files: number;
  truncated: boolean;
  options: GroupingOption[];
  recommended: Grouping;
}

export interface GroupingPreviewRequest {
  root_path?: string;
  ignore_patterns?: string[];
  library_id?: number;
  folder?: string;
}

export interface FolderInfo {
  folder: string;
  effective: Grouping;
  override: Grouping | null;
  files: number;
  orphaned: boolean;
}

export interface Collection {
  id: number;
  name: string;
  description: string;
  cover_design_id: number | null;
  cover_file_id: number | null;
  item_count: number;
  created_at: number;
  updated_at: number;
}

export interface TagCount {
  name: string;
  count: number;
}

export interface Info {
  version: string;
  commit: string;
  feedback_url: string | null;
  /** Browser on the server's machine: files can be opened in their programs. */
  local_actions: boolean;
}

export interface Session {
  authenticated: boolean;
  password_set: boolean;
  password_from_env: boolean;
}

export interface FolderTagPreview {
  tag: string;
  designs: number;
  existing: number;
}

export interface RelinkCandidate {
  file_id: number;
  design_id: number;
  design_name: string;
  library_name: string;
  rel_path: string;
  size: number;
  file_type: string;
  has_preview: boolean;
  score: number;
  reasons: ('hash' | 'name' | 'folder' | 'near_folder' | 'type' | 'size' | 'time')[];
}

export interface MissingFile {
  file_id: number;
  rel_path: string;
  library_name: string;
  design_id: number;
  design_name: string;
  missing_since: number | null;
  file_type: string;
  /** All files of the design. */
  design_files: number;
}

/** API token for external tools (the token itself is only returned on creation). */
export interface ApiToken {
  id: number;
  name: string;
  created_at: number;
  last_used_at: number | null;
}

export interface ReleaseNotes {
  en: string | null;
  de: string | null;
  /** Whole release body (fallback without language markers). */
  raw: string;
}

export interface Release {
  version: string;
  name: string | null;
  published_at: string | null;
  html_url: string;
  notes: ReleaseNotes;
  windows_asset: ReleaseAsset | null;
  /** Debian package for the server's architecture. */
  deb_asset: ReleaseAsset | null;
}

export interface ReleaseAsset {
  name: string;
  url: string;
  size: number;
  sha256: string | null;
}

export interface UpdateStatus {
  current: string;
  enabled: boolean;
  /** Set by the configuration (KRAMURI_UPDATE_CHECK). */
  locked: boolean;
  install_mode: 'windows' | 'docker' | 'deb' | 'manual';
  checked_at: number | null;
  error: string | null;
  /** Newer releases, newest first; empty = up to date. */
  releases: Release[];
  checking: boolean;
  installing: boolean;
  install_error: string | null;
  repo_url: string;
}

export interface DuplicateDesign {
  id: number;
  name: string;
  cover_file_id: number | null;
  icon_category: string;
  library_name: string;
  managed: boolean;
  /** Folder of the shared files ('' = library root). */
  folder: string;
  file_count: number;
  shared_file_ids: number[];
  /** Every file of the design is shared. */
  full_copy: boolean;
}

export interface DuplicateEntry {
  key: string;
  hashes: string[];
  files: { name: string; size: number }[];
  wasted: number;
  designs: DuplicateDesign[];
}

export interface DuplicateOverview {
  total: number;
  wasted: number;
  open_total: number;
  ignored_total: number;
  /** Designs whose every file exists elsewhere; the copy is the first design. */
  copies: DuplicateEntry[];
  copies_total: number;
  /** Files shared by designs that also hold files of their own. */
  entries: DuplicateEntry[];
  entries_total: number;
}

/** An entry of the "Open with" menu. */
export interface ProgramMenuEntry {
  /** Program id (`launch`) or preset id (`link`). */
  id: string;
  name: string;
  /** `launch`: Kramuri starts it on its machine; `link`: the program's own link. */
  method: 'launch' | 'link';
  extensions: string[];
  /** `{url}` = percent-encoded download URL. */
  link_template?: string;
  link_template_mac?: string;
}

/** A program the user added. */
export interface Program {
  id: string;
  name: string;
  path: string;
  args: string[];
  extensions: string[];
  preset: string | null;
}

export interface ProgramPreset {
  id: string;
  name: string;
  key: string;
  extensions: string[];
}

export interface ProgramSettings {
  editable: boolean;
  programs: Program[];
  links: { id: string; name: string; extensions: string[]; enabled: boolean }[];
  presets: ProgramPreset[];
}

export interface ProgramSuggestion {
  preset: string;
  name: string;
  path: string;
  args: string[];
  extensions: string[];
}
